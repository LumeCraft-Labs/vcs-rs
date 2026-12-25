use std::path::Path;
use std::process::Command;

pub fn open_directory(path: &Path) -> Result<(), String> {
    if !path.is_dir() {
        return Err(format!("目录不存在: {}", path.display()));
    }

    #[cfg(target_os = "windows")]
    let mut command = Command::new("explorer");

    #[cfg(target_os = "macos")]
    let mut command = Command::new("open");

    #[cfg(target_os = "linux")]
    let mut command = Command::new("xdg-open");

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = path;
        return Err("当前平台不支持打开目录".to_string());
    }

    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    command
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("打开目录失败: {error}"))
}
