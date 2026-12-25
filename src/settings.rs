use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::models::VideoThumbnailOptions;

const SETTINGS_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AppSettings {
    pub options: VideoThumbnailOptions,
    pub ffmpeg_path: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
struct SettingsFile {
    version: u32,
    options: VideoThumbnailOptions,
    ffmpeg_path: String,
}

impl Default for SettingsFile {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            options: VideoThumbnailOptions::default(),
            ffmpeg_path: String::new(),
        }
    }
}

pub fn load() -> Result<Option<AppSettings>, String> {
    load_from(&settings_path()?)
}

pub fn save(settings: &AppSettings) -> Result<(), String> {
    save_to(&settings_path()?, settings)
}

fn load_from(path: &Path) -> Result<Option<AppSettings>, String> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!("无法读取设置文件 {}: {error}", path.display()));
        }
    };

    let settings: SettingsFile = serde_json::from_str(&contents)
        .map_err(|error| format!("设置文件 {} 格式无效: {error}", path.display()))?;

    if settings.version != SETTINGS_VERSION {
        return Err(format!(
            "设置文件 {} 的版本 {} 不受支持",
            path.display(),
            settings.version
        ));
    }

    validate(&settings.options)
        .map_err(|error| format!("设置文件 {} 无效: {error}", path.display()))?;

    Ok(Some(AppSettings {
        options: settings.options,
        ffmpeg_path: settings.ffmpeg_path,
    }))
}

fn save_to(path: &Path, settings: &AppSettings) -> Result<(), String> {
    validate(&settings.options)?;

    let parent = path
        .parent()
        .ok_or_else(|| format!("无法确定设置文件目录: {}", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("无法创建设置目录 {}: {error}", parent.display()))?;

    let settings = SettingsFile {
        version: SETTINGS_VERSION,
        options: settings.options.clone(),
        ffmpeg_path: settings.ffmpeg_path.clone(),
    };
    let mut json = serde_json::to_string_pretty(&settings)
        .map_err(|error| format!("无法序列化设置: {error}"))?;
    json.push('\n');

    fs::write(path, json).map_err(|error| format!("无法保存设置文件 {}: {error}", path.display()))
}

fn validate(options: &VideoThumbnailOptions) -> Result<(), String> {
    if !(6..=100).contains(&options.thumbnail_count) {
        return Err("缩略图数量必须在 6 到 100 之间".to_string());
    }
    if !(3..=20).contains(&options.column_count) {
        return Err("每行列数必须在 3 到 20 之间".to_string());
    }
    if !(540..=7680).contains(&options.output_width) {
        return Err("输出宽度必须在 540 到 7680 之间".to_string());
    }
    if options.padding > 200 {
        return Err("边距不能超过 200".to_string());
    }
    if options.spacing > 200 {
        return Err("间距不能超过 200".to_string());
    }
    if options.video_info_wrap_char_count > 200 {
        return Err("合成图视频信息换行字符数不能超过 200".to_string());
    }
    Ok(())
}

fn settings_path() -> Result<PathBuf, String> {
    Ok(config_root()?.join("vcs-rs").join("settings.json"))
}

#[cfg(windows)]
fn config_root() -> Result<PathBuf, String> {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| "环境变量 %APPDATA% 不可用，无法定位设置文件".to_string())
}

#[cfg(target_os = "macos")]
fn config_root() -> Result<PathBuf, String> {
    std::env::home_dir()
        .map(|home| home.join("Library").join("Application Support"))
        .ok_or_else(|| "无法确定用户目录，无法定位设置文件".to_string())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn config_root() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("XDG_CONFIG_HOME") {
        return Ok(PathBuf::from(path));
    }

    std::env::home_dir()
        .map(|home| home.join(".config"))
        .ok_or_else(|| "无法确定用户配置目录，无法定位设置文件".to_string())
}

#[cfg(not(any(windows, unix)))]
fn config_root() -> Result<PathBuf, String> {
    Err("当前平台不支持定位用户设置文件".to_string())
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temporary_path(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir()
            .join(format!("vcs-rs-settings-{}-{unique}", std::process::id()))
            .join(name)
    }

    #[test]
    fn missing_settings_file_is_reported_as_new() {
        let path = temporary_path("settings.json");

        assert_eq!(load_from(&path).unwrap(), None);
    }

    #[test]
    fn settings_round_trip_all_thumbnail_options() {
        let path = temporary_path("settings.json");
        let settings = AppSettings {
            options: VideoThumbnailOptions {
                output_location: crate::models::OutputLocation::CustomFolder,
                custom_output_directory: r"D:\Videos\Thumbnails".to_string(),
                image_format: crate::models::ImageFormat::Png,
                thumbnail_count: 24,
                column_count: 4,
                output_width: 2560,
                filename_suffix: "_Preview".to_string(),
                video_info_wrap_char_count: 72,
                font_path: r"C:\Windows\Fonts\msyh.ttc".to_string(),
                keep_screenshots: true,
                open_directory: true,
                random_frame: true,
                ..VideoThumbnailOptions::default()
            },
            ffmpeg_path: r"D:\Tools\FFmpeg\ffmpeg.exe".to_string(),
        };

        save_to(&path, &settings).unwrap();
        let loaded = load_from(&path).unwrap().unwrap();

        assert_eq!(loaded, settings);

        fs::remove_file(path).unwrap();
    }

    #[test]
    fn invalid_settings_are_not_silently_accepted() {
        let path = temporary_path("settings.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"version":1,"options":{"thumbnail_count":0}}"#).unwrap();

        let error = load_from(&path).unwrap_err();

        assert!(error.contains("缩略图数量"));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn older_settings_without_ffmpeg_path_still_load() {
        let path = temporary_path("settings.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"version":1,"options":{}}"#).unwrap();

        let loaded = load_from(&path).unwrap().unwrap();

        assert_eq!(loaded.options, VideoThumbnailOptions::default());
        assert!(loaded.ffmpeg_path.is_empty());
        fs::remove_file(path).unwrap();
    }
}
