use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use cpui::{App, AppControl, FileDialog, FileDialogOutcome, Ui, Waker};

use crate::ffmpeg;
use crate::models::{
    GenerateResult, ImageFormat, OutputLocation, ProgressPayload, VideoInfo, VideoThumbnailOptions,
};
use crate::settings;
use crate::system;
use crate::video_thumbnailer::VideoThumbnailer;

enum WorkerMessage {
    Progress(ProgressPayload),
    Finished(Result<GenerateResult, String>),
}

pub struct VcsApp {
    ffmpeg_path: Option<String>,
    configured_ffmpeg_path: String,
    ffmpeg_warning: Option<String>,
    ffmpeg_error: Option<String>,
    video_path: String,
    video_info: Option<VideoInfo>,
    options: VideoThumbnailOptions,
    worker: Option<Receiver<WorkerMessage>>,
    progress: Option<ProgressPayload>,
    output_files: Vec<String>,
    error: Option<String>,
    settings_error: Option<String>,
    warning: Option<String>,
}

impl VcsApp {
    pub fn new() -> Self {
        let (settings, settings_error) = match settings::load() {
            Ok(Some(settings)) => (settings, None),
            Ok(None) => {
                let settings = settings::AppSettings::default();
                let error = settings::save(&settings).err();
                (settings, error)
            }
            Err(error) => (settings::AppSettings::default(), Some(error)),
        };
        let (ffmpeg_path, ffmpeg_warning, ffmpeg_error) =
            match ffmpeg::resolve_ffmpeg(&settings.ffmpeg_path) {
                Ok(selection) => (
                    Some(selection.path.to_string_lossy().into_owned()),
                    selection.warning,
                    None,
                ),
                Err(error) => (None, None, Some(error)),
            };

        Self {
            ffmpeg_path,
            configured_ffmpeg_path: settings.ffmpeg_path,
            ffmpeg_warning,
            ffmpeg_error,
            video_path: String::new(),
            video_info: None,
            options: settings.options,
            worker: None,
            progress: None,
            output_files: Vec::new(),
            error: None,
            settings_error,
            warning: None,
        }
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        let previous_settings = self.current_settings();
        self.handle_file_dialogs(ui);
        self.handle_dropped_files(ui);

        ui.scroll().fill().children(|ui| {
            ui.column().w_fill().p(24).gap(16).children(|ui| {
                ui.heading("视频缩略图生成器");
                self.render_ffmpeg_status(ui);
                self.render_video_card(ui);
                self.render_basic_options(ui);
                self.render_advanced_options(ui);
                self.persist_settings_if_changed(&previous_settings);
                self.render_error(ui);
                self.render_actions(ui);
                self.render_results(ui);
            });
        });
    }

    fn handle_file_dialogs(&mut self, ui: &mut Ui<'_>) {
        if let Some(outcome) = ui.file_dialog_outcome("select-video") {
            match outcome {
                FileDialogOutcome::Chosen([path]) => self.load_video(path.clone()),
                FileDialogOutcome::Unavailable => {
                    self.error = Some("系统无法打开视频文件选择对话框".to_string());
                }
                FileDialogOutcome::Chosen(_) | FileDialogOutcome::Cancelled => {}
                _ => {
                    self.error = Some("视频文件选择对话框返回了未支持的结果".to_string());
                }
            }
        }

        if let Some(outcome) = ui.file_dialog_outcome("select-output-directory") {
            match outcome {
                FileDialogOutcome::Chosen([path]) => {
                    self.options.custom_output_directory = path.to_string_lossy().into_owned();
                }
                FileDialogOutcome::Unavailable => {
                    self.error = Some("系统无法打开输出目录选择对话框".to_string());
                }
                FileDialogOutcome::Chosen(_) | FileDialogOutcome::Cancelled => {}
                _ => {
                    self.error = Some("输出目录选择对话框返回了未支持的结果".to_string());
                }
            }
        }

        if let Some(outcome) = ui.file_dialog_outcome("select-font") {
            match outcome {
                FileDialogOutcome::Chosen([path]) => {
                    self.options.font_path = path.to_string_lossy().into_owned();
                }
                FileDialogOutcome::Unavailable => {
                    self.error = Some("系统无法打开字体文件选择对话框".to_string());
                }
                FileDialogOutcome::Chosen(_) | FileDialogOutcome::Cancelled => {}
                _ => {
                    self.error = Some("字体文件选择对话框返回了未支持的结果".to_string());
                }
            }

            if let Some(outcome) = ui.file_dialog_outcome("select-ffmpeg") {
                match outcome {
                    FileDialogOutcome::Chosen([path]) => self.specify_ffmpeg(path),
                    FileDialogOutcome::Unavailable => {
                        self.error = Some("系统无法打开 FFmpeg 内核选择对话框".to_string());
                    }
                    FileDialogOutcome::Chosen(_) | FileDialogOutcome::Cancelled => {}
                    _ => {
                        self.error = Some("FFmpeg 内核选择对话框返回了未支持的结果".to_string());
                    }
                }
            }
        }
    }

    fn handle_dropped_files(&mut self, ui: &Ui<'_>) {
        if self.worker.is_none()
            && let Some(path) = ui.dropped_files().first().cloned()
        {
            self.load_video(path);
        }
    }

    fn load_video(&mut self, path: PathBuf) {
        self.video_path = path.to_string_lossy().into_owned();
        self.video_info = None;
        self.output_files.clear();
        self.progress = None;
        self.error = None;
        self.warning = None;

        let Some(ffmpeg_path) = &self.ffmpeg_path else {
            self.error = Some("未检测到 FFmpeg，暂时无法读取视频信息或生成缩略图".to_string());
            return;
        };

        match ffmpeg::get_video_info(ffmpeg_path, &self.video_path) {
            Ok(info) => self.video_info = Some(info),
            Err(error) => self.error = Some(format!("获取视频信息失败: {error}")),
        }
    }

    fn render_ffmpeg_status(&self, ui: &mut Ui<'_>) {
        match &self.ffmpeg_path {
            Some(path) => {
                ui.alert(display_path(path))
                    .title("已检测到 FFmpeg")
                    .success();
            }
            None => {
                let message = self
                    .ffmpeg_error
                    .as_deref()
                    .unwrap_or("未找到可用的 FFmpeg，请指定内核或将它加入系统 PATH");
                ui.alert(message).title("未检测到 FFmpeg").danger();
            }
        }

        if let Some(warning) = &self.ffmpeg_warning {
            ui.alert(warning).warning();
        }

        if ui.files_hovering() {
            ui.alert("松开即可加载视频文件").primary();
        }
    }

    fn render_video_card(&mut self, ui: &mut Ui<'_>) {
        let generating = self.worker.is_some();

        ui.card().children(|ui| {
            ui.heading("视频文件");
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text_input(&mut self.video_path)
                    .placeholder("请选择视频文件，或将文件拖入窗口")
                    .read_only()
                    .w_fill();

                if ui.button("浏览…").disabled(generating).clicked() {
                    let mut dialog = FileDialog::open_file()
                        .title("选择视频文件")
                        .filter(
                            "视频文件",
                            &[
                                "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "mpg",
                                "mpeg", "3gp", "ts",
                            ],
                        )
                        .filter("所有文件", &["*"]);
                    if let Some(directory) = Path::new(&self.video_path).parent() {
                        dialog = dialog.directory(directory);
                    }
                    ui.show_file_dialog("select-video", dialog);
                }
            });

            if let Some(info) = &self.video_info {
                ui.grid_cols(3).w_fill().gap(12).children(|ui| {
                    info_item(ui, "时长", format_duration(info.duration_secs));
                    info_item(ui, "分辨率", format!("{} × {}", info.width, info.height));
                    info_item(ui, "帧率", format!("{:.2} fps", info.fps));
                    info_item(ui, "码率", format!("{} kb/s", info.bitrate));
                    info_item(ui, "视频编码", info.video_codec.clone());
                    info_item(ui, "音频编码", info.audio_codec.clone());
                });
            }
        });
    }

    fn render_basic_options(&mut self, ui: &mut Ui<'_>) {
        let generating = self.worker.is_some();
        let image_formats = [(ImageFormat::Jpg, "JPG"), (ImageFormat::Png, "PNG")];
        let output_locations = [
            (OutputLocation::ParentFolder, "视频所在目录"),
            (OutputLocation::Desktop, "桌面"),
            (OutputLocation::CustomFolder, "自定义目录"),
        ];

        ui.card().disabled(generating).children(|ui| {
            ui.heading("基本设置");
            ui.grid_cols(3).w_fill().gap(12).children(|ui| {
                ui.field("缩略图数量").children(|ui| {
                    ui.number_input(&mut self.options.thumbnail_count, 6..=100);
                });
                ui.field("每行列数").children(|ui| {
                    ui.number_input(&mut self.options.column_count, 3..=20);
                });
                ui.field("输出宽度（px）").children(|ui| {
                    ui.number_input(&mut self.options.output_width, 540..=7680)
                        .step(2);
                });
                ui.field("图片格式").children(|ui| {
                    ui.select(&mut self.options.image_format, &image_formats)
                        .w_fill();
                });
                ui.field("输出位置").children(|ui| {
                    ui.select(&mut self.options.output_location, &output_locations)
                        .w_fill();
                });
            });

            if matches!(self.options.output_location, OutputLocation::CustomFolder) {
                ui.field("自定义输出目录").children(|ui| {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text_input(&mut self.options.custom_output_directory)
                            .w_fill();
                        if ui.button("浏览…").clicked() {
                            let mut dialog = FileDialog::open_folder().title("选择缩略图输出目录");
                            if !self.options.custom_output_directory.trim().is_empty() {
                                dialog = dialog.directory(PathBuf::from(
                                    &self.options.custom_output_directory,
                                ));
                            }
                            ui.show_file_dialog("select-output-directory", dialog);
                        }
                    });
                });
            }

            ui.flow().w_fill().gap(16).children(|ui| {
                ui.checkbox(&mut self.options.combine_screenshots, "合并为一张大图");
                ui.checkbox(&mut self.options.add_video_info, "显示视频信息");
                ui.checkbox(&mut self.options.add_timestamp, "显示时间戳");
                ui.checkbox(&mut self.options.random_frame, "随机选帧");
            });
        });
    }

    fn render_advanced_options(&mut self, ui: &mut Ui<'_>) {
        let generating = self.worker.is_some();

        ui.card().disabled(generating).children(|ui| {
            ui.collapsible("高级选项").children(|ui| {
                ui.grid_cols(3).w_fill().gap(12).children(|ui| {
                    ui.field("边距（px）").children(|ui| {
                        ui.number_input(&mut self.options.padding, 0..=200);
                    });
                    ui.field("间距（px）").children(|ui| {
                        ui.number_input(&mut self.options.spacing, 0..=200);
                    });
                    ui.field("文件名后缀").children(|ui| {
                        ui.text_input(&mut self.options.filename_suffix).w_fill();
                    });
                    ui.field("合成图视频信息换行字符数")
                        .description("0 为自动；非 0 时按字符数换行")
                        .children(|ui| {
                            ui.number_input(&mut self.options.video_info_wrap_char_count, 0..=200);
                        });
                });

                ui.field("自定义字体路径").children(|ui| {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text_input(&mut self.options.font_path)
                            .placeholder("留空则使用系统默认字体")
                            .w_fill();
                        if ui.button("浏览…").clicked() {
                            let mut dialog = FileDialog::open_file()
                                .title("选择字体文件")
                                .filter("字体文件", &["ttf", "ttc", "otf"])
                                .filter("所有文件", &["*"]);
                            if let Some(directory) = Path::new(&self.options.font_path).parent() {
                                dialog = dialog.directory(directory);
                            } else if cfg!(windows) {
                                dialog = dialog.directory(r"C:\Windows\Fonts");
                            }
                            ui.show_file_dialog("select-font", dialog);
                        }
                    });
                });

                ui.field("FFmpeg 内核")
                    .description("查找顺序：用户指定路径 > 程序同目录 > 系统 PATH")
                    .children(|ui| {
                        ui.flow().w_fill().gap(8).children(|ui| {
                            let specified = ui.button("指定FFmpeg内核");
                            let specified_clicked = if self.configured_ffmpeg_path.is_empty() {
                                specified.outline().clicked()
                            } else {
                                specified.primary().clicked()
                            };
                            if specified_clicked {
                                let current = if self.configured_ffmpeg_path.is_empty() {
                                    self.ffmpeg_path.clone()
                                } else {
                                    Some(self.configured_ffmpeg_path.clone())
                                };
                                #[cfg(windows)]
                                let mut dialog = FileDialog::open_file()
                                    .title("指定FFmpeg内核")
                                    .filter("FFmpeg 内核", &["exe"]);
                                #[cfg(not(windows))]
                                let mut dialog = FileDialog::open_file().title("指定FFmpeg内核");
                                dialog = dialog.filter("所有文件", &["*"]);
                                if let Some(directory) =
                                    current.as_deref().and_then(|path| Path::new(path).parent())
                                {
                                    dialog = dialog.directory(directory);
                                }
                                ui.show_file_dialog("select-ffmpeg", dialog);
                            }

                            let automatic = ui
                                .button("自动")
                                .tooltip("先查找程序同目录，再查找系统 PATH");
                            let automatic_clicked = if self.configured_ffmpeg_path.is_empty() {
                                automatic.primary().clicked()
                            } else {
                                automatic.outline().clicked()
                            };
                            if automatic_clicked {
                                self.restore_automatic_ffmpeg();
                            }
                        });
                    });

                ui.flow().w_fill().gap(16).children(|ui| {
                    ui.checkbox(&mut self.options.draw_shadow, "绘制阴影");
                    ui.checkbox(&mut self.options.draw_border, "绘制边框");
                    ui.checkbox(&mut self.options.keep_screenshots, "保留单帧截图");
                    ui.checkbox(&mut self.options.open_directory, "完成后打开目录");
                });
            });
        });
    }

    fn render_error(&mut self, ui: &mut Ui<'_>) {
        let error = self.error.clone();
        if let Some(error) = error
            && ui.alert(error).danger().closable().closed()
        {
            self.error = None;
        }

        let settings_error = self.settings_error.clone();
        if let Some(settings_error) = settings_error
            && ui.alert(settings_error).danger().closable().closed()
        {
            self.settings_error = None;
        }
    }

    fn persist_settings_if_changed(&mut self, previous: &settings::AppSettings) {
        let current = self.current_settings();
        if current == *previous {
            return;
        }

        self.settings_error = settings::save(&current).err();
    }

    fn current_settings(&self) -> settings::AppSettings {
        settings::AppSettings {
            options: self.options.clone(),
            ffmpeg_path: self.configured_ffmpeg_path.clone(),
        }
    }

    fn specify_ffmpeg(&mut self, path: &Path) {
        let path = match ffmpeg::validate_ffmpeg(path) {
            Ok(path) => path,
            Err(error) => {
                self.error = Some(format!("指定的 FFmpeg 内核不可用: {error}"));
                return;
            }
        };

        self.configured_ffmpeg_path = path.to_string_lossy().into_owned();
        self.ffmpeg_path = Some(self.configured_ffmpeg_path.clone());
        self.ffmpeg_warning = None;
        self.ffmpeg_error = None;
        self.refresh_video_info_after_ffmpeg_change();
    }

    fn restore_automatic_ffmpeg(&mut self) {
        self.configured_ffmpeg_path.clear();
        match ffmpeg::resolve_ffmpeg("") {
            Ok(selection) => {
                self.ffmpeg_path = Some(selection.path.to_string_lossy().into_owned());
                self.ffmpeg_warning = selection.warning;
                self.ffmpeg_error = None;
            }
            Err(error) => {
                self.ffmpeg_path = None;
                self.ffmpeg_warning = None;
                self.ffmpeg_error = Some(error);
            }
        }
        self.refresh_video_info_after_ffmpeg_change();
    }

    fn refresh_video_info_after_ffmpeg_change(&mut self) {
        self.video_info = None;
        if self.video_path.is_empty() {
            return;
        }

        let Some(ffmpeg_path) = &self.ffmpeg_path else {
            return;
        };
        match ffmpeg::get_video_info(ffmpeg_path, &self.video_path) {
            Ok(info) => self.video_info = Some(info),
            Err(error) => self.error = Some(format!("切换 FFmpeg 后读取视频信息失败: {error}")),
        }
    }

    fn render_actions(&mut self, ui: &mut Ui<'_>) {
        let generating = self.worker.is_some();
        let custom_output_missing =
            matches!(self.options.output_location, OutputLocation::CustomFolder)
                && self.options.custom_output_directory.trim().is_empty();
        let can_generate = self.ffmpeg_path.is_some()
            && self.video_info.is_some()
            && !generating
            && !custom_output_missing;

        ui.card().children(|ui| {
            ui.row().w_fill().gap(16).items_center().children(|ui| {
                let clicked = ui
                    .button(if generating {
                        "正在生成…"
                    } else {
                        "开始生成"
                    })
                    .primary()
                    .disabled(!can_generate)
                    .clicked();

                if let Some(progress) = &self.progress {
                    ui.column().w_fill().gap(6).children(|ui| {
                        let fraction = if progress.total == 0 {
                            0.0
                        } else {
                            f64::from(progress.current) / f64::from(progress.total)
                        };
                        ui.progress(fraction).w_fill().aria_label("生成进度");
                        ui.text(format_args!(
                            "{}（{}/{}）",
                            progress.status, progress.current, progress.total
                        ))
                        .text_sm()
                        .muted();
                    });
                }

                if clicked {
                    self.start_generation(ui.waker());
                }
            });
        });
    }

    fn render_results(&mut self, ui: &mut Ui<'_>) {
        let warning = self.warning.clone();
        if let Some(warning) = warning {
            ui.alert(warning).warning();
        }

        if self.output_files.is_empty() {
            return;
        }

        ui.card().children(|ui| {
            ui.heading("生成结果");
            ui.column().w_fill().gap(6).children(|ui| {
                for path in &self.output_files {
                    ui.text(path).text_sm().selectable();
                }
            });

            if ui.button("打开所在目录").clicked() {
                let directory = self
                    .output_files
                    .first()
                    .and_then(|path| Path::new(path).parent())
                    .map(Path::to_path_buf);
                self.error = match directory {
                    Some(directory) => system::open_directory(&directory).err(),
                    None => Some("无法确定输出文件所在目录".to_string()),
                };
            }
        });
    }

    fn start_generation(&mut self, waker: Waker) {
        if self.worker.is_some() {
            return;
        }

        let (ffmpeg_path, options, video_path) = match (
            self.ffmpeg_path.clone(),
            Some(self.options.clone()),
            (!self.video_path.is_empty()).then(|| self.video_path.clone()),
        ) {
            (Some(ffmpeg_path), Some(options), Some(video_path)) => {
                (ffmpeg_path, options, video_path)
            }
            _ => {
                self.error = Some("请先选择视频文件并确认 FFmpeg 可用".to_string());
                return;
            }
        };

        self.error = None;
        self.warning = None;
        self.output_files.clear();
        self.progress = Some(ProgressPayload {
            current: 0,
            total: options.thumbnail_count + 1,
            status: "正在准备生成任务…".to_string(),
        });

        let (sender, receiver) = std::sync::mpsc::channel();
        self.worker = Some(receiver);

        std::thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress_waker = waker.clone();
            let mut thumbnailer = VideoThumbnailer::new(ffmpeg_path, options);
            let result = thumbnailer.generate(&video_path, move |payload| {
                if progress_sender
                    .send(WorkerMessage::Progress(payload))
                    .is_ok()
                {
                    progress_waker.wake();
                }
            });
            let _ = sender.send(WorkerMessage::Finished(result));
            waker.wake();
        });
    }

    fn poll_worker(&mut self) {
        let Some(receiver) = self.worker.take() else {
            return;
        };

        let mut keep_listening = true;
        loop {
            match receiver.try_recv() {
                Ok(WorkerMessage::Progress(progress)) => self.progress = Some(progress),
                Ok(WorkerMessage::Finished(result)) => {
                    self.finish_generation(result);
                    keep_listening = false;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.error = Some("缩略图生成任务意外终止".to_string());
                    keep_listening = false;
                    break;
                }
            }
        }

        if keep_listening {
            self.worker = Some(receiver);
        }
    }

    fn finish_generation(&mut self, result: Result<GenerateResult, String>) {
        match result {
            Ok(result) => {
                self.output_files = result.output_files;
                self.video_info = Some(result.video_info);
                self.warning = result.warning;
            }
            Err(error) => self.error = Some(format!("生成失败: {error}")),
        }
    }
}

impl App for VcsApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        VcsApp::ui(self, ui);
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.poll_worker();
        if app.windows().is_empty() {
            app.quit();
        }
    }
}

fn info_item(ui: &mut Ui<'_>, label: &str, value: impl std::fmt::Display) {
    ui.column().gap(2).children(|ui| {
        ui.text(label).text_sm().muted();
        ui.text(value).selectable();
    });
}

fn display_path(path: &str) -> String {
    let bytes = path.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
    {
        format!("{}\u{2060}{}", &path[..2], &path[2..])
    } else {
        path.to_string()
    }
}

fn format_duration(secs: f64) -> String {
    let total_secs = secs as u64;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    format!("{hours:02}:{minutes:02}:{seconds:02}")
}

#[cfg(test)]
mod tests {
    use super::display_path;

    #[test]
    fn windows_drive_root_stays_with_the_next_component() {
        assert_eq!(
            display_path(r"C:\Tools\ffmpeg.exe"),
            "C:\u{2060}\\Tools\\ffmpeg.exe"
        );
    }

    #[test]
    fn non_drive_paths_are_unchanged() {
        assert_eq!(
            display_path(r"\\server\share\ffmpeg.exe"),
            r"\\server\share\ffmpeg.exe"
        );
        assert_eq!(display_path("/usr/bin/ffmpeg"), "/usr/bin/ffmpeg");
    }
}
