// Tauri 后端

mod commands;
mod ffmpeg;
mod models;
mod video_thumbnailer;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_shell::init())
        .invoke_handler(tauri::generate_handler![
            commands::check_ffmpeg,
            commands::get_video_info,
            commands::generate_thumbnails,
            commands::get_default_options,
            commands::open_directory,
        ])
        .run(tauri::generate_context!())
        .expect("启动应用失败");
}
