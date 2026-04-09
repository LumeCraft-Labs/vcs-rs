// FFmpeg CLI 封装

use crate::models::VideoInfo;
use regex::Regex;
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

/// 在系统 PATH 中查找 ffmpeg 可执行文件
pub fn find_ffmpeg() -> Option<String> {
    let name = if cfg!(target_os = "windows") {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };

    let mut cmd = Command::new(name);
    cmd.arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW

    match cmd.status() {
        Ok(status) if status.success() => Some(name.to_string()),
        _ => None,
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

    let output = cmd.output()
        .map_err(|e| format!("无法执行 FFmpeg: {}", e))?;

    // FFmpeg 的信息输出在 stderr 中
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    let mut info = VideoInfo {
        file_path: video_path.to_string(),
        ..Default::default()
    };

    // 解析时长和比特率
    // 格式: Duration: 00:15:32.10, start: 0.000000, bitrate: 1095 kb/s
    let duration_re = Regex::new(
        r"Duration:\s*(\d{2}):(\d{2}):(\d{2})\.(\d{2}),.*?bitrate:\s*(\d+)\s*kb/s",
    )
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
    let video_re = Regex::new(
        r"Stream\s+#\d+:\d+(?:\(.+?\))?:\s*Video:\s*(\S+)",
    )
    .unwrap();

    let resolution_re = Regex::new(
        r"Video:.*?(\d{2,5})x(\d{2,5})",
    )
    .unwrap();

    let fps_re = Regex::new(
        r"([\d.]+)\s+fps",
    )
    .unwrap();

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
    let audio_re =
        Regex::new(r"Stream\s+#\d+:\d+(?:\(.+?\))?:\s*Audio:\s*(\S+)").unwrap();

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

    let output = cmd.output()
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
    fn test_parse_video_info_from_stderr() {
        // 模拟 FFmpeg 典型输出
        let stderr = r#"
Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'test.mp4':
  Duration: 00:05:30.24, start: 0.000000, bitrate: 2500 kb/s
    Stream #0:0(und): Video: h264 (High), yuv420p, 1920x1080, 2300 kb/s, 30.00 fps
    Stream #0:1(und): Audio: aac (LC), 44100 Hz, stereo, 192 kb/s
"#;

        // 测试时长解析
        let duration_re = Regex::new(
            r"Duration:\s*(\d{2}):(\d{2}):(\d{2})\.(\d{2}),.*?bitrate:\s*(\d+)\s*kb/s",
        )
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
