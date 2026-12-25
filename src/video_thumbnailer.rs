// 核心逻辑

use crate::ffmpeg;
use crate::models::*;
use ab_glyph::FontRef;
use ab_glyph::PxScale;
use image::{DynamicImage, Rgba, RgbaImage};
use imageproc::drawing;
use std::path::{Path, PathBuf};
use unicode_segmentation::UnicodeSegmentation;

/// 视频缩略图生成器
pub struct VideoThumbnailer {
    pub ffmpeg_path: String,
    pub options: VideoThumbnailOptions,
    pub video_info: Option<VideoInfo>,
}

impl VideoThumbnailer {
    pub fn new(ffmpeg_path: String, options: VideoThumbnailOptions) -> Self {
        Self {
            ffmpeg_path,
            options,
            video_info: None,
        }
    }

    /// 主入口：生成缩略图
    /// `on_progress` 回调在每完成一帧提取后调用
    pub fn generate<F>(
        &mut self,
        video_path: &str,
        on_progress: F,
    ) -> Result<GenerateResult, String>
    where
        F: Fn(ProgressPayload),
    {
        // 第一步：获取视频信息
        // total = 帧数 + 1（最后一步用于合成/保存）
        let total_steps = self.options.thumbnail_count + 1;
        on_progress(ProgressPayload {
            current: 0,
            total: total_steps,
            status: "正在获取视频信息...".to_string(),
        });

        let video_info = ffmpeg::get_video_info(&self.ffmpeg_path, video_path)?;

        if video_info.duration_secs <= 0.0 {
            return Err("视频时长为零，无法生成缩略图".to_string());
        }

        self.video_info = Some(video_info.clone());

        // 第二步：逐帧提取截图到临时目录
        let mut temp_thumbnails = Vec::new();
        let output_dir = self.get_output_directory(video_path)?;
        let temp_dir = self.get_temp_directory(video_path)?;

        for i in 0..self.options.thumbnail_count {
            let timestamp_secs = if self.options.random_frame {
                self.get_random_time_slice(i, video_info.duration_secs)
            } else {
                self.get_time_slice(video_info.duration_secs) * (i + 1) as f64
            };

            let media_filename = Path::new(video_path)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();

            let filename = format!(
                "{}-{}.{}",
                media_filename,
                timestamp_secs as u64,
                self.options.image_format.extension()
            );
            let temp_path = temp_dir.join(&filename);

            on_progress(ProgressPayload {
                current: i,
                total: total_steps,
                status: format!("正在提取第 {} 帧...", i + 1),
            });

            ffmpeg::extract_frame(
                &self.ffmpeg_path,
                video_path,
                timestamp_secs,
                temp_path.to_string_lossy().as_ref(),
            )?;

            temp_thumbnails.push(VideoThumbnailInfo {
                file_path: temp_path.to_string_lossy().to_string(),
                timestamp_secs,
            });

            on_progress(ProgressPayload {
                current: i + 1,
                total: total_steps,
                status: format!("已完成第 {} 帧", i + 1),
            });
        }

        // 第三步：合成或直接返回
        on_progress(ProgressPayload {
            current: self.options.thumbnail_count,
            total: total_steps,
            status: "正在合成图片...".to_string(),
        });

        let (output_files, warning) = self.finish(&temp_thumbnails, video_path, &output_dir)?;

        on_progress(ProgressPayload {
            current: total_steps,
            total: total_steps,
            status: "生成完成！".to_string(),
        });

        Ok(GenerateResult {
            output_files,
            video_info,
            warning,
        })
    }

    /// 完成处理：合成大图或返回单帧列表
    fn finish(
        &self,
        temp_thumbnails: &[VideoThumbnailInfo],
        video_path: &str,
        output_dir: &Path,
    ) -> Result<(Vec<String>, Option<String>), String> {
        if temp_thumbnails.is_empty() {
            return Err("没有成功提取到任何帧".to_string());
        }

        let mut output_files = Vec::new();

        if self.options.combine_screenshots {
            // 合成一张大图
            let combined = self.combine_screenshots(temp_thumbnails)?;

            let media_filename = Path::new(video_path)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();

            let output_path = output_dir.join(format!(
                "{}{}.{}",
                media_filename,
                self.options.filename_suffix,
                self.options.image_format.extension()
            ));

            // JPEG 不支持 RGBA，需先转 RGB
            if matches!(self.options.image_format, ImageFormat::Jpg) {
                let rgb_img = DynamicImage::ImageRgba8(combined).to_rgb8();
                rgb_img
                    .save(&output_path)
                    .map_err(|e| format!("保存合成图片失败: {}", e))?;
            } else {
                combined
                    .save(&output_path)
                    .map_err(|e| format!("保存合成图片失败: {}", e))?;
            }

            output_files.push(output_path.to_string_lossy().to_string());

            // 如果不保留单独截图，则删除临时文件
            if !self.options.keep_screenshots {
                for thumb in temp_thumbnails {
                    let _ = std::fs::remove_file(&thumb.file_path);
                }
            }
        } else {
            // 直接返回各帧文件
            for thumb in temp_thumbnails {
                output_files.push(thumb.file_path.clone());
            }
        }

        let warning = if self.options.open_directory {
            match output_files.first() {
                Some(first) => {
                    let dir = Path::new(first).parent().unwrap_or(output_dir);
                    crate::system::open_directory(dir)
                        .err()
                        .map(|error| format!("图片已生成，但无法打开输出目录: {error}"))
                }
                None => Some("图片已生成，但无法确定输出目录".to_string()),
            }
        } else {
            None
        };

        Ok((output_files, warning))
    }

    /// 合并所有截图为一张网格大图
    fn combine_screenshots(&self, thumbnails: &[VideoThumbnailInfo]) -> Result<RgbaImage, String> {
        // 加载所有缩略图并按需缩放
        let mut images: Vec<DynamicImage> = Vec::new();

        // 反算单个缩略图宽度，使合成后接近目标宽度（后续会精确缩放到 output_width）
        let target_width = self.options.output_width.max(540);
        let effective_thumb_width = {
            let cols = self.options.column_count;
            let total_spacing = (cols - 1) * self.options.spacing + self.options.padding * 2;
            if target_width > total_spacing {
                (target_width - total_spacing) / cols
            } else {
                256
            }
        };

        for thumb in thumbnails {
            let img = image::open(&thumb.file_path)
                .map_err(|e| format!("加载截图失败 {}: {}", thumb.file_path, e))?;

            let img = if effective_thumb_width > 0 && img.width() != effective_thumb_width {
                let new_width = effective_thumb_width;
                let new_height =
                    (new_width as f64 / img.width() as f64 * img.height() as f64) as u32;
                img.resize_exact(new_width, new_height, image::imageops::FilterType::Lanczos3)
            } else {
                img
            };

            images.push(img);
        }

        if images.is_empty() {
            return Err("没有可合成的截图".to_string());
        }

        // 加载字体
        let font = self.load_font()?;

        // 计算视频信息文字高度
        let info_string = if self.options.add_video_info {
            self.video_info
                .as_ref()
                .map(|vi| vi.to_info_string())
                .unwrap_or_default()
        } else {
            String::new()
        };

        // 字体大小按画布宽度缩放（基准：1920px 宽时 info=48px, timestamp=32px）
        let scale_factor = target_width as f64 / 1920.0;
        let info_size = (48.0 * scale_factor).round().max(16.0) as f32;
        let info_font_scale = PxScale {
            x: info_size,
            y: info_size,
        };
        let line_height = (info_size * 1.3).round() as u32;

        // 将信息文字按画布可用宽度自动换行
        let max_text_width = target_width.saturating_sub(self.options.padding * 2);
        let info_lines: Vec<String> = if !info_string.is_empty() {
            let mut lines = Vec::new();
            for raw_line in info_string.lines() {
                lines.extend(self.wrap_text(raw_line, max_text_width, info_font_scale, &font));
            }
            lines
        } else {
            Vec::new()
        };
        let info_string_height = if !info_lines.is_empty() {
            line_height * info_lines.len() as u32
        } else {
            0u32
        };

        // 计算网格布局
        let column_count = self.options.column_count;
        let thumb_width = images[0].width();
        let thumb_height = images[0].height();

        let canvas_width = (self.options.padding * 2)
            + (thumb_width * column_count)
            + ((column_count - 1) * self.options.spacing);

        let row_count = (images.len() as f64 / column_count as f64).ceil() as u32;

        let canvas_height = (self.options.padding * 3)
            + info_string_height
            + (thumb_height * row_count)
            + ((row_count - 1) * self.options.spacing);

        // 创建画布，填充 WhiteSmoke (#F5F5F5) 背景
        let mut canvas =
            RgbaImage::from_pixel(canvas_width, canvas_height, Rgba([245, 245, 245, 255]));

        // 绘制视频信息文字（逐行）
        if !info_lines.is_empty() {
            for (line_idx, line) in info_lines.iter().enumerate() {
                drawing::draw_text_mut(
                    &mut canvas,
                    Rgba([0, 0, 0, 255]),
                    self.options.padding as i32,
                    (self.options.padding + line_height * line_idx as u32) as i32,
                    info_font_scale,
                    &font,
                    line,
                );
            }
        }

        // 逐帧绘制到网格
        let mut idx = 0usize;
        let mut offset_y = (self.options.padding * 2 + info_string_height) as i64;

        let ts_size = (32.0 * scale_factor).round().max(12.0) as f32;
        let timestamp_font_scale = PxScale {
            x: ts_size,
            y: ts_size,
        };

        for _row in 0..row_count {
            let mut offset_x = self.options.padding as i64;

            for _col in 0..column_count {
                if idx >= images.len() {
                    break;
                }

                // 绘制阴影
                if self.options.draw_shadow {
                    let shadow_offset: i64 = 3;
                    let shadow_color = Rgba([0, 0, 0, 75]);
                    let shadow_rect = imageproc::rect::Rect::at(
                        (offset_x + shadow_offset) as i32,
                        (offset_y + shadow_offset) as i32,
                    )
                    .of_size(thumb_width, thumb_height);
                    drawing::draw_filled_rect_mut(&mut canvas, shadow_rect, shadow_color);
                }

                // 粘贴缩略图
                image::imageops::overlay(
                    &mut canvas,
                    images[idx].as_rgba8().unwrap_or(&images[idx].to_rgba8()),
                    offset_x,
                    offset_y,
                );

                // 绘制边框
                if self.options.draw_border {
                    let border_rect = imageproc::rect::Rect::at(offset_x as i32, offset_y as i32)
                        .of_size(thumb_width, thumb_height);
                    drawing::draw_hollow_rect_mut(&mut canvas, border_rect, Rgba([0, 0, 0, 255]));
                }

                // 绘制时间戳
                if self.options.add_timestamp {
                    let timestamp_text = thumbnails[idx].format_timestamp();
                    let text_x = offset_x as i32 + 10;
                    let text_y = offset_y as i32 + 10;

                    // 先画黑色阴影文字
                    drawing::draw_text_mut(
                        &mut canvas,
                        Rgba([0, 0, 0, 200]),
                        text_x + 1,
                        text_y + 1,
                        timestamp_font_scale,
                        &font,
                        &timestamp_text,
                    );
                    // 再画白色前景文字
                    drawing::draw_text_mut(
                        &mut canvas,
                        Rgba([255, 255, 255, 255]),
                        text_x,
                        text_y,
                        timestamp_font_scale,
                        &font,
                        &timestamp_text,
                    );
                }

                idx += 1;
                offset_x += (thumb_width + self.options.spacing) as i64;
            }

            offset_y += (thumb_height + self.options.spacing) as i64;
        }

        // 精确缩放到用户指定的 output_width，保持宽高比，强制偶数
        let final_width = target_width & !1; // 强制偶数
        if canvas.width() != final_width {
            let scale = final_width as f64 / canvas.width() as f64;
            let final_height = ((canvas.height() as f64 * scale).round() as u32 + 1) & !1;
            let dynamic = DynamicImage::ImageRgba8(canvas);
            Ok(dynamic
                .resize_exact(
                    final_width,
                    final_height,
                    image::imageops::FilterType::Lanczos3,
                )
                .to_rgba8())
        } else {
            // 画布宽度恰好匹配，只需确保高度为偶数
            let h = canvas.height();
            if h % 2 != 0 {
                let dynamic = DynamicImage::ImageRgba8(canvas);
                Ok(dynamic
                    .resize_exact(
                        final_width,
                        (h + 1) & !1,
                        image::imageops::FilterType::Lanczos3,
                    )
                    .to_rgba8())
            } else {
                Ok(canvas)
            }
        }
    }

    /// 加载字体：优先使用用户指定字体，否则使用系统默认字体
    fn load_font(&self) -> Result<FontRef<'static>, String> {
        // 如果用户指定了自定义字体路径
        if !self.options.font_path.is_empty() {
            let font_data = std::fs::read(&self.options.font_path)
                .map_err(|e| format!("无法读取字体文件 {}: {}", self.options.font_path, e))?;
            let font_data = Box::leak(font_data.into_boxed_slice());
            return FontRef::try_from_slice(font_data)
                .map_err(|e| format!("字体文件格式无效: {}", e));
        }

        // 使用系统默认字体
        Self::load_system_default_font()
    }

    /// 加载系统默认字体
    fn load_system_default_font() -> Result<FontRef<'static>, String> {
        // Windows: 优先 msyh.ttc（微软雅黑），然后 simhei.ttf, arial.ttf
        // Linux: /usr/share/fonts 下查找
        // macOS: /System/Library/Fonts 下查找
        let candidates = if cfg!(target_os = "windows") {
            vec![
                r"C:\Windows\Fonts\msyh.ttc",
                r"C:\Windows\Fonts\msyhbd.ttc",
                r"C:\Windows\Fonts\simhei.ttf",
                r"C:\Windows\Fonts\arial.ttf",
            ]
        } else if cfg!(target_os = "macos") {
            vec![
                "/System/Library/Fonts/PingFang.ttc",
                "/System/Library/Fonts/STHeiti Light.ttc",
                "/System/Library/Fonts/Helvetica.ttc",
            ]
        } else {
            vec![
                "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            ]
        };

        for path in &candidates {
            if Path::new(path).exists() {
                let font_data =
                    std::fs::read(path).map_err(|e| format!("读取系统字体失败: {}", e))?;
                let font_data = Box::leak(font_data.into_boxed_slice());
                return FontRef::try_from_slice(font_data)
                    .map_err(|e| format!("系统字体格式无效: {}", e));
            }
        }

        Err("未找到可用的系统字体，请在设置中指定字体路径".to_string())
    }

    /// 计算等间距时间片（秒）
    /// 用 count+1 作除数，确保最后一帧不会落在视频末尾（FFmpeg 无法提取）
    fn get_time_slice(&self, duration_secs: f64) -> f64 {
        duration_secs / (self.options.thumbnail_count + 1) as f64
    }

    /// 计算随机时间片（在第 index 个时间段内随机取值）
    fn get_random_time_slice(&self, index: u32, duration_secs: f64) -> f64 {
        let count = self.options.thumbnail_count + 2;
        let slice = duration_secs / count as f64;

        let start = slice * (index + 1) as f64;
        let end = slice * (index + 2) as f64;

        // 使用简单的伪随机：基于时间的随机种子
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos() as f64
            / u32::MAX as f64;
        start + seed * (end - start)
    }

    /// 获取临时文件目录（跟随输出位置，在其中创建 _vcs_tmp 子目录）
    fn get_temp_directory(&self, video_path: &str) -> Result<PathBuf, String> {
        let base = self.get_output_directory(video_path)?;
        let dir = base.join("_vcs_tmp");
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("无法创建临时目录 {}: {}", dir.display(), e))?;
        Ok(dir)
    }

    /// 获取输出目录
    fn get_output_directory(&self, video_path: &str) -> Result<PathBuf, String> {
        let dir = match self.options.output_location {
            OutputLocation::ParentFolder => Path::new(video_path)
                .parent()
                .unwrap_or(Path::new("."))
                .to_path_buf(),
            OutputLocation::Desktop => {
                #[cfg(target_os = "windows")]
                {
                    std::env::var("USERPROFILE")
                        .map(|p| PathBuf::from(p).join("Desktop"))
                        .unwrap_or_else(|_| PathBuf::from("."))
                }
                #[cfg(not(target_os = "windows"))]
                {
                    std::env::var("HOME")
                        .map(|p| PathBuf::from(p).join("Desktop"))
                        .unwrap_or_else(|_| PathBuf::from("."))
                }
            }
            OutputLocation::CustomFolder => PathBuf::from(&self.options.custom_output_directory),
        };

        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("无法创建输出目录 {}: {}", dir.display(), e))?;

        Ok(dir)
    }

    /// 按像素宽度自动换行文本
    fn wrap_text(
        &self,
        text: &str,
        max_width: u32,
        scale: PxScale,
        font: &FontRef<'_>,
    ) -> Vec<String> {
        if text.is_empty() {
            return vec![text.to_string()];
        }

        if self.options.video_info_wrap_char_count > 0 {
            return wrap_graphemes(text, self.options.video_info_wrap_char_count as usize);
        }

        let text_width = |value: &str| drawing::text_size(scale, font, value).0;
        if text_width(text) <= max_width {
            return vec![text.to_string()];
        }

        let mut lines = Vec::new();
        let mut line = String::new();
        for character in text.chars() {
            let mut candidate = line.clone();
            candidate.push(character);
            if !line.is_empty() && text_width(&candidate) > max_width {
                lines.push(line);
                line = character.to_string();
            } else {
                line = candidate;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }

        lines
    }
}

fn wrap_graphemes(text: &str, limit: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut count = 0;

    for grapheme in text.graphemes(true) {
        if count == limit {
            lines.push(std::mem::take(&mut line));
            count = 0;
        }
        line.push_str(grapheme);
        count += 1;
    }
    if !line.is_empty() {
        lines.push(line);
    }

    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapping_uses_actual_glyph_width_instead_of_m_width() {
        let thumbnailer = VideoThumbnailer::new(String::new(), VideoThumbnailOptions::default());
        let font = VideoThumbnailer::load_system_default_font().unwrap();
        let scale = PxScale::from(48.0);
        let text = "i".repeat(80);
        let measured_width = drawing::text_size(scale, &font, &text).0;

        let lines = thumbnailer.wrap_text(&text, measured_width + 1, scale, &font);

        assert_eq!(lines, [text]);
    }

    #[test]
    fn explicit_wrapping_keeps_emoji_graphemes_together() {
        let text = "甲👩‍👩‍👧‍👦乙👍🏽丙";

        assert_eq!(wrap_graphemes(text, 2), ["甲👩‍👩‍👧‍👦", "乙👍🏽", "丙"]);
    }
}
