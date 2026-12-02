#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod app;
mod boolean;
mod calibration;
mod decoration;
mod dimensional;
mod material_manager;
mod pattern;
mod primitive;
mod print_workspace;
mod printer_manager;
mod recovery;
mod render;
mod tools;
mod work;

use std::path::PathBuf;

use eframe::egui;

fn main() -> eframe::Result {
    let mut arguments = std::env::args_os().skip(1);
    let first = arguments.next();
    let explicit_portable = first
        .as_deref()
        .is_some_and(|argument| argument == "--portable");
    let input = if explicit_portable {
        arguments.next()
    } else {
        first
    }
    .map(PathBuf::from);
    let persistence_path = std::env::current_exe().ok().and_then(|executable| {
        let folder = executable.parent()?;
        (explicit_portable || folder.join("portable.flag").is_file())
            .then(|| folder.join("Data").join("preferences.ron"))
    });
    let recovery_path = persistence_path
        .as_deref()
        .and_then(std::path::Path::parent)
        .map(std::path::Path::to_path_buf)
        .or_else(|| eframe::storage_dir("TNTMesh"))
        .map(|directory| directory.join("Recovery"));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("TNTMesh")
            .with_title("TNTMesh")
            .with_inner_size([1340., 850.])
            .with_min_inner_size([770., 540.])
            .with_icon(app::icon()),
        renderer: eframe::Renderer::Wgpu,
        depth_buffer: 32,
        persistence_path,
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
            Ok(Box::new(app::App::new(context, input, recovery_path)))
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
