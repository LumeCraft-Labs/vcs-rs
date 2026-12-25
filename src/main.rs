#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod ffmpeg;
mod models;
mod settings;
mod system;
mod video_thumbnailer;

fn main() -> Result<(), cpui::Error> {
    let icon = cpui::Bitmap::from_png(include_bytes!("../assets/icon.png"))
        .expect("内置应用图标不是有效的 PNG");
    let (light_theme, dark_theme) = themes();
    let options = cpui::Options::new("视频缩略图生成器")
        .size(900, 720)
        .min_size(800, 520)
        .centered()
        .app_id("com.vcs-rs.tool")
        .icon(icon)
        .themes(light_theme, dark_theme)
        .locale(cpui::Locale::zh_cn());

    cpui::run(options, app::VcsApp::new())
}

fn themes() -> (cpui::Theme, cpui::Theme) {
    let light = cpui::Theme::light()
        .with_base_color(cpui::BaseColor::Slate)
        .with_accent(cpui::Color::hex(0x4f46e5));
    let light = cpui::Theme {
        background: cpui::Color::hex(0xeaf0f8),
        surface: cpui::Color::hex(0xfcfdff),
        shadow: cpui::Color::hex(0x334155).alpha(0.12),
        ..light
    };

    let dark = cpui::Theme::dark()
        .with_base_color(cpui::BaseColor::Slate)
        .with_accent(cpui::Color::hex(0x818cf8));
    let dark = cpui::Theme {
        background: cpui::Color::hex(0x0b1220),
        surface: cpui::Color::hex(0x162033),
        ..dark
    };

    (light, dark)
}
