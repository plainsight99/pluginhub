//! PluginHub: a native desktop manager for installed audio plugins.
//!
//! Pure Rust. The UI is egui, drawn straight to OpenGL by eframe (glow) in a native
//! window from winit; there is no browser engine or web view anywhere.
//!
//! Run with `--screenshot <file.png>` to render one frame to a PNG and exit
//! (used for automated checks).

mod app;
mod ops;
mod scanner;
mod store;
mod tools;
mod vault;
mod views;

use std::path::{Path, PathBuf};

pub fn save_png(path: &Path, img: &egui::ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.size[0] as u32, img.size[1] as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    let data: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
    w.write_image_data(&data).map_err(|e| e.to_string())
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let screenshot = args.iter().position(|a| a == "--screenshot").and_then(|i| args.get(i + 1)).map(PathBuf::from);

    // An empty icon tells eframe to leave the app bundle's own icon in place instead of egui's "e".
    let mut viewport = egui::ViewportBuilder::default().with_inner_size([1440.0, 920.0]).with_min_inner_size([900.0, 600.0]).with_title("PluginHub").with_icon(egui::IconData::default());
    if screenshot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let mut options = eframe::NativeOptions { viewport, persist_window: screenshot.is_none(), ..Default::default() };
    if screenshot.is_some() {
        options.run_and_return = true;
        #[cfg(target_os = "macos")]
        {
            options.event_loop_builder = Some(Box::new(|b| {
                use winit::platform::macos::EventLoopBuilderExtMacOS;
                b.with_activate_ignoring_other_apps(false);
            }));
        }
    }
    eframe::run_native(
        "PluginHub",
        options,
        Box::new(move |cc| {
            let a = app::App::new(cc, screenshot.clone());
            cc.egui_ctx.set_zoom_factor(a.store.settings.text_scale.clamp(0.7, 1.6));
            Ok(Box::new(a))
        }),
    )
}
