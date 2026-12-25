// 数据模型

use serde::{Deserialize, Serialize};

/// 输出位置类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputLocation {
    /// 视频文件所在文件夹
    ParentFolder,
    /// 用户桌面
    Desktop,
    /// 自定义文件夹
    CustomFolder,
}

impl Default for OutputLocation {
    fn default() -> Self {
        Self::ParentFolder
    }
}

/// 输出图像格式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageFormat {
    Png,
    Jpg,
}

impl Default for ImageFormat {
    fn default() -> Self {
        Self::Jpg
    }
}

impl ImageFormat {
    /// 获取文件扩展名
    pub fn extension(&self) -> &str {
        match self {
            Self::Png => "png",
            Self::Jpg => "jpg",
        }
    }
}

/// 视频缩略图生成选项
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoThumbnailOptions {
    /// 输出位置类型
    pub output_location: OutputLocation,
    /// 自定义输出目录
    pub custom_output_directory: String,
    /// 输出图像格式
    pub image_format: ImageFormat,
    /// 提取缩略图总数
    pub thumbnail_count: u32,
    /// 文件名后缀
    pub filename_suffix: String,
    /// 合成图视频信息换行字符数（0 表示按实际字形宽度自动换行）
    pub video_info_wrap_char_count: u32,
    /// 是否随机选帧
    pub random_frame: bool,
    /// 合并后是否保留单独截图
    pub keep_screenshots: bool,
    /// 完成后是否打开输出目录
    pub open_directory: bool,
    /// 最终合并图输出宽度（最小 540，必须为偶数）
    pub output_width: u32,
    /// 是否合并为一张大图
    pub combine_screenshots: bool,
    /// 边距（像素）
    pub padding: u32,
    /// 缩略图间距（像素）
    pub spacing: u32,
    /// 每行列数
    pub column_count: u32,
    /// 是否添加视频信息文字
    pub add_video_info: bool,
    /// 是否添加时间戳
    pub add_timestamp: bool,
    /// 是否绘制阴影
    pub draw_shadow: bool,
    /// 是否绘制边框
    pub draw_border: bool,
    /// 自定义字体路径（留空使用系统默认字体）
    pub font_path: String,
}

impl Default for VideoThumbnailOptions {
    fn default() -> Self {
        Self {
            output_location: OutputLocation::default(),
            custom_output_directory: String::new(),
            image_format: ImageFormat::default(),
            thumbnail_count: 9,
            filename_suffix: "_Thumbnail".to_string(),
            video_info_wrap_char_count: 0,
            random_frame: false,
            keep_screenshots: false,
            open_directory: false,
            output_width: 1920,
            combine_screenshots: true,
            padding: 10,
            spacing: 10,
            column_count: 3,
            add_video_info: true,
            add_timestamp: true,
            draw_shadow: true,
            draw_border: true,
            font_path: String::new(),
        }
    }
}

/// 视频信息（由 FFmpeg 解析获得）
#[derive(Debug, Clone, Default)]
pub struct VideoInfo {
    /// 视频文件路径
    pub file_path: String,
    /// 视频时长（秒）
    pub duration_secs: f64,
    /// 码率 (kb/s)
    pub bitrate: u32,
    /// 视频编码器
    pub video_codec: String,
    /// 视频宽度
    pub width: u32,
    /// 视频高度
    pub height: u32,
    /// 帧率
    pub fps: f64,
    /// 音频编码器
    pub audio_codec: String,
}

impl VideoInfo {
    /// 格式化为信息字符串
    pub fn to_info_string(&self) -> String {
        let filename = std::path::Path::new(&self.file_path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();

        let duration = self.format_duration();

        let mut text = format!(
            "文件名: {}\n时长: {}\n码率: {} kb/s",
            filename, duration, self.bitrate
        );

        if !self.video_codec.is_empty() {
            text += &format!(
                "\n视频编码: {}\n分辨率: {}x{}\n帧率: {:.2}",
                self.video_codec, self.width, self.height, self.fps
            );
        }

        if !self.audio_codec.is_empty() {
            text += &format!("\n音频编码: {}", self.audio_codec);
        }

        text
    }

    /// 将秒数格式化为 HH:MM:SS
    fn format_duration(&self) -> String {
        let total_secs = self.duration_secs as u64;
        let hours = total_secs / 3600;
        let minutes = (total_secs % 3600) / 60;
        let seconds = total_secs % 60;
        format!("{:02}:{:02}:{:02}", hours, minutes, seconds)
    }
}

/// 单个缩略图信息
#[derive(Debug, Clone)]
pub struct VideoThumbnailInfo {
    /// 临时截图文件路径
    pub file_path: String,
    /// 截取的时间戳（秒）
    pub timestamp_secs: f64,
}

impl VideoThumbnailInfo {
    /// 将时间戳格式化为 HH:MM:SS
    pub fn format_timestamp(&self) -> String {
        let total_secs = self.timestamp_secs as u64;
        let hours = total_secs / 3600;
        let minutes = (total_secs % 3600) / 60;
        let seconds = total_secs % 60;
        format!("{:02}:{:02}:{:02}", hours, minutes, seconds)
    }
}

/// 进度通知载荷
#[derive(Debug, Clone)]
pub struct ProgressPayload {
    /// 当前完成数
    pub current: u32,
    /// 总数
    pub total: u32,
    /// 状态描述
    pub status: String,
}

/// 生成结果
#[derive(Debug, Clone)]
pub struct GenerateResult {
    /// 输出文件路径列表
    pub output_files: Vec<String>,
    /// 视频信息
    pub video_info: VideoInfo,
    /// 不影响生成结果的非致命问题
    pub warning: Option<String>,
}
