mod backend;
mod models;
mod ui;

use ui::SwlistApp;

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/swlist.png"))
        .expect("invalid assets/swlist.png");
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 640.0])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "swlist",
        options,
        Box::new(|_cc| Ok(Box::new(SwlistApp::default()))),
    )
}

