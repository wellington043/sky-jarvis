#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod fish_form;
mod paint;
mod permission;
mod ui;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080., 712.])
            .with_min_inner_size([992., 684.])
            .with_icon(paint::app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Sky Jarvis",
        options,
        Box::new(|cc| Ok(Box::new(ui::App::new(&cc.egui_ctx)))),
    )
}
