use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime},
};

use eframe::egui;
use fs4::FileExt;
use tntmesh_core::{Error, Project, Result, load, save};

const PREFIX: &str = "draft-";
const SNAPSHOT: &str = "project.tntmesh";
const LABEL: &str = "name.txt";
const LOCK: &str = "session.lock";
const FIRST_WRITE: Duration = Duration::from_secs(3);
const INTERVAL: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct Entry {
    directory: PathBuf,
    pub name: Option<String>,
    pub modified: SystemTime,
}

impl Entry {
    pub fn open(self) -> Result<(Arc<Draft>, Project)> {
        let draft = Draft::claim(self.directory)?.ok_or(Error::Invalid(
            "This recovery copy is open in another TNTMesh window",
        ))?;
        let path = draft.directory.join(SNAPSHOT);
        if !is_regular_file(&path) {
            return Err(Error::Invalid("This recovery copy is no longer available"));
        }
        let project = load(&path)?;
        Ok((draft, project))
    }
}

pub struct Draft {
    directory: PathBuf,
    lock: Option<File>,
    discard: AtomicBool,
}

impl Draft {
    fn create(root: &Path, label: Option<&str>) -> io::Result<Arc<Self>> {
        fs::create_dir_all(root)?;
        let folder = tempfile::Builder::new().prefix(PREFIX).tempdir_in(root)?;
        let path = folder.path().join(LOCK);
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)?;
        FileExt::lock(&lock)?;
        if let Some(label) = label {
            fs::write(folder.path().join(LABEL), label)?;
        }
        Ok(Arc::new(Self {
            directory: folder.keep(),
            lock: Some(lock),
            discard: AtomicBool::new(false),
        }))
    }

    fn claim(directory: PathBuf) -> io::Result<Option<Arc<Self>>> {
        let path = directory.join(LOCK);
        if !fs::symlink_metadata(&directory)?.is_dir() || !is_regular_file(&path) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Invalid recovery folder",
            ));
        }
        let lock = OpenOptions::new().read(true).write(true).open(path)?;
        match FileExt::try_lock(&lock) {
            Ok(()) => Ok(Some(Arc::new(Self {
                directory,
                lock: Some(lock),
                discard: AtomicBool::new(false),
            }))),
            Err(fs4::TryLockError::WouldBlock) => Ok(None),
            Err(fs4::TryLockError::Error(error)) => Err(error),
        }
    }

    fn write(&self, project: &Project) -> Result<()> {
        save(&self.directory.join(SNAPSHOT), project)
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        if self.discard.load(Ordering::Relaxed) {
            // Remove the snapshot before releasing the lock so a scanner cannot reopen it.
            if let Err(error) = fs::remove_file(self.directory.join(SNAPSHOT))
                && error.kind() != io::ErrorKind::NotFound
            {
                return;
            }
            let _ = fs::remove_file(self.directory.join(LABEL));
            drop(self.lock.take());
            let _ = fs::remove_file(self.directory.join(LOCK));
            let _ = fs::remove_dir(&self.directory);
        }
    }
}

fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
}

fn list(root: &Path) -> io::Result<Vec<Entry>> {
    let folders = match fs::read_dir(root) {
        Ok(folders) => folders,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut entries = Vec::new();
    for folder in folders.flatten().filter(|entry| {
        entry.file_type().is_ok_and(|kind| kind.is_dir())
            && entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(PREFIX))
    }) {
        let directory = folder.path();
        let snapshot = directory.join(SNAPSHOT);
        if !is_regular_file(&snapshot) {
            continue;
        }
        let Ok(Some(_draft)) = Draft::claim(directory.clone()) else {
            continue;
        };
        let Ok(modified) = snapshot.metadata().and_then(|metadata| metadata.modified()) else {
            continue;
        };
        let label_path = directory.join(LABEL);
        let name = if is_regular_file(&label_path) {
            File::open(label_path).ok().and_then(|file| {
                let mut name = String::new();
                file.take(1024).read_to_string(&mut name).ok()?;
                (!name.is_empty()).then_some(name)
            })
        } else {
            None
        };
        entries.push(Entry {
            directory,
            name,
            modified,
        });
    }
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.modified));
    Ok(entries)
}

struct Write {
    draft: Arc<Draft>,
    revision: u64,
    task: JoinHandle<Result<()>>,
}

pub struct Recovery {
    root: Option<PathBuf>,
    draft: Option<Arc<Draft>>,
    pending: Option<Write>,
    written: Option<u64>,
    due: Option<Instant>,
}

impl Recovery {
    pub fn new(root: Option<PathBuf>) -> Self {
        Self {
            root,
            draft: None,
            pending: None,
            written: None,
            due: None,
        }
    }

    pub fn entries(&self) -> io::Result<Vec<Entry>> {
        self.root.as_deref().map_or_else(|| Ok(Vec::new()), list)
    }

    pub fn adopt(&mut self, draft: Arc<Draft>, revision: u64) {
        self.clear();
        self.draft = Some(draft);
        self.written = Some(revision);
    }

    pub fn clear(&mut self) {
        if let Some(draft) = self.draft.take() {
            draft.discard.store(true, Ordering::Relaxed);
        }
        self.written = None;
        self.due = None;
    }

    pub fn tick(
        &mut self,
        ctx: &egui::Context,
        project: &Project,
        path: Option<&Path>,
        dirty_revision: Option<u64>,
    ) -> Result<()> {
        if dirty_revision.is_none() {
            self.clear();
        }
        if let Some(write) = &self.pending
            && write.task.is_finished()
        {
            let write = self.pending.take().expect("finished recovery write");
            let result = write
                .task
                .join()
                .unwrap_or(Err(Error::Invalid("Recovery writer stopped unexpectedly")));
            if self
                .draft
                .as_ref()
                .is_some_and(|draft| Arc::ptr_eq(draft, &write.draft))
            {
                if result.is_err() {
                    self.due = Some(Instant::now() + INTERVAL);
                    ctx.request_repaint_after(INTERVAL);
                }
                result?;
                self.written = Some(write.revision);
            }
        }
        let (Some(root), Some(revision)) = (&self.root, dirty_revision) else {
            return Ok(());
        };
        if self.pending.is_some() {
            ctx.request_repaint_after(Duration::from_millis(150));
            return Ok(());
        }
        if self.written == Some(revision) {
            return Ok(());
        }
        let now = Instant::now();
        let due = *self.due.get_or_insert(now + FIRST_WRITE);
        if due > now {
            ctx.request_repaint_after(due.duration_since(now));
            return Ok(());
        }
        self.due = Some(now + INTERVAL);
        if self.draft.is_none() {
            let label = path
                .and_then(Path::file_name)
                .and_then(|name| name.to_str())
                .or_else(|| {
                    project
                        .objects
                        .iter()
                        .find(|object| object.visible)
                        .map(|object| object.name.as_str())
                });
            self.draft = Some(Draft::create(root, label).inspect_err(|_| {
                ctx.request_repaint_after(INTERVAL);
            })?);
        }
        let draft = self.draft.as_ref().expect("recovery draft").clone();
        let writer = draft.clone();
        let project = project.clone();
        let wake = ctx.clone();
        let task = thread::spawn(move || {
            let result = writer.write(&project);
            wake.request_repaint();
            result
        });
        self.pending = Some(Write {
            draft,
            revision,
            task,
        });
        ctx.request_repaint_after(Duration::from_millis(150));
        Ok(())
    }
}

impl Drop for Recovery {
    fn drop(&mut self) {
        // An explicitly discarded snapshot must not be published after the app closes.
        if let Some(write) = self.pending.take()
            && write.draft.discard.load(Ordering::Relaxed)
        {
            let _ = write.task.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_survives_a_session_and_is_separate_from_the_original()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let temporary = tempfile::tempdir()?;
        let root = temporary.path().join("Recovery");
        let original_path = temporary.path().join("Figurine.tntmesh");
        save(&original_path, &Project::default())?;
        let mut edited = Project::default();
        edited.material = "ABS-like 2".to_owned();
        let draft = Draft::create(&root, Some("Figurine.tntmesh"))?;
        draft.write(&edited)?;
        assert!(list(&root)?.is_empty(), "a live draft must stay hidden");
        drop(draft);
        let entry = list(&root)?.pop().ok_or("no recovery copy")?;
        assert_eq!(entry.name.as_deref(), Some("Figurine.tntmesh"));
        let (draft, result) = entry.clone().open()?;
        assert_eq!(result.material, "ABS-like 2");
        assert!(entry.open().is_err(), "claiming an open draft must fail");
        assert_eq!(load(&original_path)?.material, "");
        let mut recovery = Recovery::new(Some(root.clone()));
        recovery.adopt(draft, 1);
        recovery.clear();
        assert!(
            list(&root)?.is_empty(),
            "a completed recovery must be removed"
        );
        Ok(())
    }

    #[test]
    fn discarding_while_a_checkpoint_runs_does_not_leave_a_stale_copy()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let mut recovery = Recovery::new(Some(root.path().to_path_buf()));
        recovery.due = Some(Instant::now());
        recovery.tick(
            &egui::Context::default(),
            &Project::default(),
            None,
            Some(1),
        )?;
        assert!(recovery.pending.is_some());
        recovery.clear();
        drop(recovery);
        assert_eq!(fs::read_dir(root.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn unreadable_snapshot_is_left_available_after_a_failed_open()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let draft = Draft::create(root.path(), None)?;
        fs::write(draft.directory.join(SNAPSHOT), b"invalid project")?;
        drop(draft);
        let entry = list(root.path())?.pop().ok_or("no recovery copy")?;
        assert!(entry.open().is_err());
        assert_eq!(list(root.path())?.len(), 1);
        Ok(())
    }
}
