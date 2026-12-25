// FFmpeg CLI 封装

use crate::models::VideoInfo;
use regex::Regex;
use std::ffi::OsStr;
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone)]
pub struct FfmpegSelection {
    pub path: PathBuf,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FfmpegSource {
    User,
    ApplicationDirectory,
    Path,
}

#[derive(Debug, Clone)]
struct FfmpegCandidate {
    path: PathBuf,
    source: FfmpegSource,
}

impl FfmpegSource {
    fn label(self) -> &'static str {
        match self {
            Self::User => "用户指定路径",
            Self::ApplicationDirectory => "程序同目录",
            Self::Path => "系统 PATH",
        }
    }
}

pub fn resolve_ffmpeg(configured_path: &str) -> Result<FfmpegSelection, String> {
    let configured_path = (!configured_path.trim().is_empty()).then(|| Path::new(configured_path));
    let application_directory = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf));
    let path = std::env::var_os("PATH");
    let candidates = ffmpeg_candidates(
        configured_path,
        application_directory.as_deref(),
        path.as_deref(),
    );

    let mut configured_error = None;
    for candidate in candidates {
        match validate_ffmpeg(&candidate.path) {
            Ok(path) => {
                let warning = configured_error.map(|error| {
                    format!(
                        "用户指定的 FFmpeg 内核不可用（{error}），已回退到{}：{}",
                        candidate.source.label(),
                        path.display()
                    )
                });
                return Ok(FfmpegSelection { path, warning });
            }
            Err(error) if candidate.source == FfmpegSource::User => {
                configured_error = Some(error);
            }
            Err(_) => {}
        }
    }

    let mut message =
        "未找到可用的 FFmpeg；查找顺序为用户设置路径、程序同目录、系统 PATH".to_string();
    if let Some(error) = configured_error {
        message.push_str(&format!("。用户设置路径无效：{error}"));
    }
    Err(message)
}

pub fn validate_ffmpeg(path: &Path) -> Result<PathBuf, String> {
    if path.as_os_str().is_empty() {
        return Err("FFmpeg 路径为空".to_string());
    }

    let path = std::path::absolute(path)
        .map_err(|error| format!("无法解析 FFmpeg 路径 {}: {error}", path.display()))?;
    let metadata = std::fs::metadata(&path)
        .map_err(|error| format!("无法访问 {}: {error}", path.display()))?;
    if !metadata.is_file() {
        return Err(format!("{} 不是可执行文件", path.display()));
    }

    let mut cmd = Command::new(&path);
    cmd.arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW

    match cmd.status() {
        Ok(status) if status.success() => Ok(path),
        Ok(status) => Err(format!(
            "{} 无法启动 FFmpeg（退出码 {}）",
            path.display(),
            status
        )),
        Err(error) => Err(format!("无法执行 {}: {error}", path.display())),
    }
}

fn ffmpeg_candidates(
    configured_path: Option<&Path>,
    application_directory: Option<&Path>,
    path: Option<&OsStr>,
) -> Vec<FfmpegCandidate> {
    let executable = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let mut candidates: Vec<FfmpegCandidate> = Vec::new();

    let mut push = |candidate: FfmpegCandidate| {
        if !candidates
            .iter()
            .any(|known: &FfmpegCandidate| same_path(&known.path, &candidate.path))
        {
            candidates.push(candidate);
        }
    };

    if let Some(path) = configured_path {
        push(FfmpegCandidate {
            path: path.to_path_buf(),
            source: FfmpegSource::User,
        });
    }

    if let Some(directory) = application_directory {
        push(FfmpegCandidate {
            path: directory.join(executable),
            source: FfmpegSource::ApplicationDirectory,
        });
    }

    if let Some(path) = path {
        for directory in std::env::split_paths(path) {
            push(FfmpegCandidate {
                path: directory.join(executable),
                source: FfmpegSource::Path,
            });
        }
    }

    candidates
}

fn same_path(left: &Path, right: &Path) -> bool {
    if cfg!(windows) {
        left.to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy())
    } else {
        left == right
    }
}

/// 通过 FFmpeg 获取视频信息
/// 执行 `ffmpeg -i "{video_path}"` 并解析 stderr 输出
pub fn get_video_info(ffmpeg_path: &str, video_path: &str) -> Result<VideoInfo, String> {
    let mut cmd = Command::new(ffmpeg_path);
    cmd.args(["-i", video_path])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW

    let output = cmd
        .output()
        .map_err(|e| format!("无法执行 FFmpeg: {}", e))?;

    // FFmpeg 的信息输出在 stderr 中
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    let mut info = VideoInfo {
        file_path: video_path.to_string(),
        ..Default::default()
    };

    // 解析时长和比特率
    // 格式: Duration: 00:15:32.10, start: 0.000000, bitrate: 1095 kb/s
    let duration_re =
        Regex::new(r"Duration:\s*(\d{2}):(\d{2}):(\d{2})\.(\d{2}),.*?bitrate:\s*(\d+)\s*kb/s")
            .unwrap();

    if let Some(caps) = duration_re.captures(&stderr) {
        let hours: f64 = caps[1].parse().unwrap_or(0.0);
        let minutes: f64 = caps[2].parse().unwrap_or(0.0);
        let seconds: f64 = caps[3].parse().unwrap_or(0.0);
        let centisecs: f64 = caps[4].parse().unwrap_or(0.0);
        info.duration_secs = hours * 3600.0 + minutes * 60.0 + seconds + centisecs / 100.0;
        info.bitrate = caps[5].parse().unwrap_or(0);
    } else {
        return Err("无法解析视频时长，文件可能不是有效的视频".to_string());
    }

    // 解析视频流信息
    // 格式: Stream #0:0(und): Video: h264 (High) (...), yuv420p(...), 1920x1080 [SAR 1:1 DAR 16:9], ..., 23.98 fps
    // 分辨率和帧率之间可能有很多内容（含方括号），需要分开匹配
    let video_re = Regex::new(r"Stream\s+#\d+:\d+(?:\(.+?\))?:\s*Video:\s*(\S+)").unwrap();

    let resolution_re = Regex::new(r"Video:.*?(\d{2,5})x(\d{2,5})").unwrap();

    let fps_re = Regex::new(r"([\d.]+)\s+fps").unwrap();

    if let Some(caps) = video_re.captures(&stderr) {
        info.video_codec = caps[1].trim_end_matches(',').to_string();
    }
    if let Some(caps) = resolution_re.captures(&stderr) {
        info.width = caps[1].parse().unwrap_or(0);
        info.height = caps[2].parse().unwrap_or(0);
    }
    if let Some(caps) = fps_re.captures(&stderr) {
        info.fps = caps[1].parse().unwrap_or(0.0);
    }

    // 解析音频流信息
    // 格式: Stream #0:1: Audio: aac (LC), ...
    let audio_re = Regex::new(r"Stream\s+#\d+:\d+(?:\(.+?\))?:\s*Audio:\s*(\S+)").unwrap();

    if let Some(caps) = audio_re.captures(&stderr) {
        info.audio_codec = caps[1].trim_end_matches(',').to_string();
    }

    Ok(info)
}

/// 提取视频中指定时间戳的单帧
/// 执行 `ffmpeg -ss {timestamp} -i "{video}" -f image2 -vframes 1 -y "{output}"`
pub fn extract_frame(
    ffmpeg_path: &str,
    video_path: &str,
    timestamp_secs: f64,
    output_path: &str,
) -> Result<(), String> {
    let mut cmd = Command::new(ffmpeg_path);
    cmd.args([
        "-ss",
        &format!("{:.2}", timestamp_secs),
        "-i",
        video_path,
        "-f",
        "image2",
        "-vframes",
        "1",
        "-y",
        output_path,
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW

    let output = cmd
        .output()
        .map_err(|e| format!("FFmpeg 帧提取失败: {}", e))?;

    if !std::path::Path::new(output_path).exists() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "帧提取失败，FFmpeg 未生成输出文件。时间戳: {:.2}s\n{}",
            timestamp_secs, stderr
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffmpeg_candidates_follow_configured_app_then_path_order() {
        let configured = Path::new(r"D:\Tools\FFmpeg\ffmpeg.exe");
        let application = Path::new(r"C:\Program Files\vcs-rs");
        let path = std::env::join_paths([
            Path::new(r"D:\Media\bin"),
            Path::new(r"E:\Portable Apps\FFmpeg"),
        ])
        .unwrap();

        let candidates = ffmpeg_candidates(Some(configured), Some(application), Some(&path));
        let sources: Vec<_> = candidates
            .iter()
            .map(|candidate| candidate.source)
            .collect();

        assert_eq!(
            sources,
            [
                FfmpegSource::User,
                FfmpegSource::ApplicationDirectory,
                FfmpegSource::Path,
                FfmpegSource::Path,
            ]
        );
        assert_eq!(candidates[0].path, configured);
        assert_eq!(
            candidates[1].path,
            application.join(if cfg!(windows) {
                "ffmpeg.exe"
            } else {
                "ffmpeg"
            })
        );
    }

    #[test]
    fn duplicate_ffmpeg_candidates_keep_the_highest_priority_source() {
        let app_directory = Path::new(r"C:\vcs-rs");
        let configured = app_directory.join(if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        });

        let candidates = ffmpeg_candidates(Some(&configured), Some(app_directory), None);

        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].source, FfmpegSource::User);
    }

    #[test]
    fn test_parse_video_info_from_stderr() {
        // 模拟 FFmpeg 典型输出
        let stderr = r#"
Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'test.mp4':
  Duration: 00:05:30.24, start: 0.000000, bitrate: 2500 kb/s
    Stream #0:0(und): Video: h264 (High), yuv420p, 1920x1080, 2300 kb/s, 30.00 fps
    Stream #0:1(und): Audio: aac (LC), 44100 Hz, stereo, 192 kb/s
"#;

        // 测试时长解析
        let duration_re =
            Regex::new(r"Duration:\s*(\d{2}):(\d{2}):(\d{2})\.(\d{2}),.*?bitrate:\s*(\d+)\s*kb/s")
                .unwrap();

        let caps = duration_re.captures(stderr).unwrap();
        let hours: f64 = caps[1].parse().unwrap();
        let minutes: f64 = caps[2].parse().unwrap();
        let seconds: f64 = caps[3].parse().unwrap();
        let centisecs: f64 = caps[4].parse().unwrap();
        let duration = hours * 3600.0 + minutes * 60.0 + seconds + centisecs / 100.0;

        assert!((duration - 330.24).abs() < 0.01);

        let bitrate: u32 = caps[5].parse().unwrap();
        assert_eq!(bitrate, 2500);
    }
}
