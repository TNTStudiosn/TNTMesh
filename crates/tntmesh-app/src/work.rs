use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

use eframe::egui;
use tntmesh_core::mesh_health::Topology;
use tntmesh_core::{Error, Project, Result, boolean::Region};

use crate::recovery::Draft;

#[derive(Clone, Copy)]
pub enum Job {
    Import,
    Example,
    Open,
    Recover,
    Save,
    Export,
    Export3mf,
    Cut,
    Connector,
    Calibration,
    Decoration,
    Primitive,
    Boolean,
    Pattern,
    Validate,
    Diagnose,
    Clean,
    Arrange,
    FitPrinter,
}

pub enum Outcome {
    Edited(Project, Option<u64>, bool),
    BooleanPreview(Project, Vec<(u64, Region)>),
    Opened(Project, PathBuf),
    Recovered(Project, Arc<Draft>, Option<String>),
    Saved(PathBuf),
    Exported(PathBuf),
    Validated(Vec<(String, Result<f64>)>),
    Diagnosed(u64, Topology),
}

#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);

impl Cancellation {
    fn requested(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub fn checkpoint(&self) -> Result<()> {
        if self.requested() {
            Err(Error::Invalid("Operation canceled"))
        } else {
            Ok(())
        }
    }
}

pub struct Worker {
    pub job: Job,
    pub inbox: mpsc::Receiver<Result<Outcome>>,
    cancellation: Cancellation,
}

impl Worker {
    pub fn start(
        ctx: &egui::Context,
        job: Job,
        execute: impl FnOnce(Cancellation) -> Result<Outcome> + Send + 'static,
    ) -> Self {
        let (sender, inbox) = mpsc::channel();
        let ctx = ctx.clone();
        let cancellation = Cancellation::default();
        let token = cancellation.clone();
        thread::spawn(move || {
            let _ = sender.send(token.checkpoint().and_then(|()| execute(token)));
            ctx.request_repaint();
        });
        Self {
            job,
            inbox,
            cancellation,
        }
    }

    pub fn can_cancel(&self) -> bool {
        matches!(
            self.job,
            Job::Import
                | Job::Example
                | Job::Open
                | Job::Recover
                | Job::Cut
                | Job::Connector
                | Job::Decoration
                | Job::Primitive
                | Job::Boolean
                | Job::Pattern
                | Job::Validate
                | Job::Diagnose
                | Job::Clean
                | Job::Arrange
                | Job::FitPrinter
                | Job::Export3mf
        ) && !self.canceled()
    }

    pub fn canceled(&self) -> bool {
        self.cancellation.requested()
    }

    pub fn cancel(&self) {
        if self.can_cancel() {
            self.cancellation.0.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_reaches_the_next_background_checkpoint()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let (entered, stage_started) = mpsc::sync_channel(0);
        let (resume, stage_finished) = mpsc::sync_channel(0);
        let worker = Worker::start(&egui::Context::default(), Job::Import, move |cancel| {
            entered.send(()).expect("test waiting");
            stage_finished.recv().expect("test resumed");
            cancel.checkpoint()?;
            Ok(Outcome::Edited(Project::default(), None, false))
        });
        stage_started.recv()?;
        worker.cancel();
        resume.send(())?;
        assert!(worker.canceled());
        assert!(worker.inbox.recv()?.is_err());
        Ok(())
    }
}
