use std::{path::PathBuf, sync::mpsc, thread};

use eframe::egui;
use tntmesh_core::{Project, Result};

#[derive(Clone, Copy)]
pub enum Job {
    Import,
    Example,
    Open,
    Save,
    Export,
    Cut,
    Connector,
    Calibration,
    Decoration,
    Validate,
}

pub enum Outcome {
    Edited(Project, Option<u64>, bool),
    Opened(Project, PathBuf),
    Saved(PathBuf),
    Exported(PathBuf),
    Validated(Vec<(String, Result<f64>)>),
}

pub struct Worker {
    pub job: Job,
    pub inbox: mpsc::Receiver<Result<Outcome>>,
}

impl Worker {
    pub fn start(
        ctx: &egui::Context,
        job: Job,
        execute: impl FnOnce() -> Result<Outcome> + Send + 'static,
    ) -> Self {
        let (sender, inbox) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = sender.send(execute());
            ctx.request_repaint();
        });
        Self { job, inbox }
    }
}
