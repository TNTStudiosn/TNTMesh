#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod app;
mod calibration;
mod render;
mod tools;
mod work;

use std::path::PathBuf;

use eframe::egui;

fn main() -> eframe::Result {
    let input = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("TNTMesh")
            .with_title("TNTMesh")
            .with_inner_size([1340., 850.])
            .with_min_inner_size([770., 540.])
            .with_icon(app::icon()),
        renderer: eframe::Renderer::Wgpu,
        depth_buffer: 32,
        ..Default::default()
    };
    let result = eframe::run_native(
        "TNTMesh",
        options,
        Box::new(move |context| {
            let renderer = context
                .wgpu_render_state
                .as_ref()
                .ok_or("A wgpu graphics adapter is required")?;
            render::init(renderer);
            Ok(Box::new(app::App::new(context, input)))
        }),
    );
    if let Err(error) = &result {
        rfd::MessageDialog::new()
            .set_title("TNTMesh")
            .set_level(rfd::MessageLevel::Error)
            .set_description(error.to_string())
            .show();
    }
    result
}
