// Tauri 命令层

use crate::ffmpeg;
use crate::models::*;
use crate::video_thumbnailer::VideoThumbnailer;
use tauri::ipc::Channel;

/// 检测系统中是否安装了 FFmpeg
#[tauri::command]
pub async fn check_ffmpeg() -> Result<String, String> {
    match ffmpeg::find_ffmpeg() {
        Some(path) => Ok(path),
        None => Err("未在系统 PATH 中找到 FFmpeg，请先安装 FFmpeg 并确保其在系统路径中".to_string()),
    }
}

/// 获取视频文件信息
#[tauri::command]
pub async fn get_video_info(ffmpeg_path: String, video_path: String) -> Result<VideoInfo, String> {
    ffmpeg::get_video_info(&ffmpeg_path, &video_path)
}

/// 生成视频缩略图（主命令）
/// 通过 Channel 实时报告进度
#[tauri::command]
pub async fn generate_thumbnails(
    video_path: String,
    options: VideoThumbnailOptions,
    ffmpeg_path: String,
    on_progress: Channel<ProgressPayload>,
) -> Result<GenerateResult, String> {
    // 在独立线程中执行，避免阻塞主线程
    let (tx, rx) = std::sync::mpsc::channel();

    std::thread::spawn(move || {
        let mut thumbnailer = VideoThumbnailer::new(ffmpeg_path, options);
        let result = thumbnailer.generate(&video_path, |payload| {
            let _ = on_progress.send(payload);
        });
        let _ = tx.send(result);
    });

    rx.recv()
        .map_err(|e| format!("任务执行失败: {}", e))?
}

/// 获取默认选项
#[tauri::command]
pub fn get_default_options() -> VideoThumbnailOptions {
    VideoThumbnailOptions::default()
}

/// 打开指定目录（资源管理器）
#[tauri::command]
pub fn open_directory(path: String) -> Result<(), String> {
    let dir = std::path::Path::new(&path);
    if !dir.exists() {
        return Err(format!("目录不存在: {}", path));
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("打开目录失败: {}", e))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("打开目录失败: {}", e))?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("打开目录失败: {}", e))?;
    }
    Ok(())
}
