#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod calendar_form;
mod consultas;
mod fish_form;
mod glass;
mod inbox;
mod paint;
mod permission;
mod rotinas;
mod sky;
mod ui;
mod voice_form;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let size = [1120., 744.];
    #[cfg(feature = "screenshot")]
    let size = match std::env::var("SKY_JARVIS_SIZE").as_deref() {
        Ok("small") => [960., 680.],
        Ok("large") => [1440., 960.],
        _ => size,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(size)
            .with_min_inner_size([960., 680.])
            .with_icon(paint::app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Sky Jarvis",
        options,
        Box::new(|cc| Ok(Box::new(ui::App::new(&cc.egui_ctx)))),
    )
}
