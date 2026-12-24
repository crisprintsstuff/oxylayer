//! Independent, atomic recovery projects. A sibling lock prevents another
//! instance from taking over a live document. Never write the original path.
use crate::OxyLayerApp;
use eframe::egui;
use oxylayer_io::{Project, ProjectFile};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    thread::JoinHandle,
    time::{Duration, Instant},
};

// Only one background encoder at a time, even with many large tabs.
static ENCODER: std::sync::Mutex<()> = std::sync::Mutex::new(());
const INTERVAL: Duration = Duration::from_secs(30);

struct FileSlot {
    path: PathBuf,
    _lock: File,
    job: Option<JoinHandle<Result<(), String>>>,
    last: Option<Project>,
}

impl FileSlot {
    fn claim(path: PathBuf) -> Result<Option<Self>, String> {
        let file = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.with_extension("lock"))
            .map_err(|e| e.to_string())?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self {
                path,
                _lock: file,
                job: None,
                last: None,
            })),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn finish(&mut self) -> Result<(), String> {
        if let Some(job) = self.job.take() {
            let result = job
                .join()
                .unwrap_or_else(|_| Err("recovery worker stopped".into()));
            if result.is_err() {
                self.last = None;
            }
            result?;
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Backup {
    pub recovered: bool,
    slot: Option<FileSlot>,
}

impl Backup {
    pub fn clear(&mut self) -> Result<(), String> {
        // Clearing a file alone does not mark a recovered document as saved.
        // Quit may still be cancelled if a different tab fails cleanup.
        if let Some(slot) = self.slot.as_mut() {
            // Wait for a pending write before removing a saved/discarded tab.
            let _ = slot.finish();
            let lock = slot.path.with_extension("lock");
            if let Err(e) = fs::remove_file(&slot.path) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    return Err(e.to_string());
                }
            }
            self.slot = None;
            let _ = fs::remove_file(lock);
        }
        Ok(())
    }

    fn update(&mut self, root: &Path, snapshot: &Project) -> Result<(), String> {
        if self.slot.is_none() {
            self.slot = FileSlot::claim(root.join(format!("{}.oxy", uuid::Uuid::new_v4())))?;
        }
        let slot = self.slot.as_mut().ok_or("recovery file already in use")?;
        if slot.job.as_ref().is_some_and(|job| !job.is_finished()) {
            return Ok(());
        }
        slot.finish()?;
        if slot.last.as_ref() == Some(snapshot) {
            return Ok(());
        }
        let project = snapshot.clone();
        let path = slot.path.clone();
        slot.job = Some(
            std::thread::Builder::new()
                .name("project-recovery".into())
                .spawn(move || {
                    let _guard = ENCODER.lock().unwrap_or_else(|e| e.into_inner());
                    ProjectFile::save_project(&project, path).map_err(|e| e.to_string())
                })
                .map_err(|e| e.to_string())?,
        );
        slot.last = Some(snapshot.clone());
        Ok(())
    }
}

impl OxyLayerApp {
    pub(super) fn start_recovery(&mut self, root: PathBuf, max_size: usize) -> Result<(), String> {
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        self.tabs.directory = Some(root.clone());
        let mut skipped = 0;
        for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().is_none_or(|e| e != "oxy")
                || path
                    .file_stem()
                    .and_then(|v| v.to_str())
                    .and_then(|v| uuid::Uuid::parse_str(v).ok())
                    .is_none()
            {
                continue;
            }
            let Some(mut slot) = FileSlot::claim(path)? else {
                continue;
            };
            match ProjectFile::load_project(&slot.path) {
                Ok(project) if crate::project_ui::renderable(&project.document, max_size) => {
                    slot.last = Some(project.clone());
                    self.open_tab(project, None);
                    self.backup = Backup {
                        recovered: true,
                        slot: Some(slot),
                    };
                    self.status_message =
                        "Recovered unsaved changes. Save As to keep a copy.".into();
                }
                _ => skipped += 1,
            }
        }
        if skipped > 0 {
            return Err(format!(
                "{skipped} recovery files could not be opened and were kept on disk"
            ));
        }
        Ok(())
    }

    pub(super) fn recovery_tick(&mut self, ctx: &egui::Context) {
        let Some(root) = self.tabs.directory.as_ref() else {
            return;
        };
        if self.close_confirmed {
            return;
        }
        if !self.has_unsaved_changes() && self.backup.slot.is_some() {
            if let Err(e) = self.backup.clear() {
                self.status_message = format!("Recovery cleanup failed. {e}");
            }
        }
        let elapsed = self.tabs.last_check.elapsed();
        if elapsed < INTERVAL {
            ctx.request_repaint_after(INTERVAL - elapsed);
            return;
        }
        self.tabs.last_check = Instant::now();
        ctx.request_repaint_after(INTERVAL);
        if self.has_unsaved_changes() {
            let project = self.snapshot();
            if let Err(e) = self.backup.update(root, &project) {
                self.status_message = format!("Autosave failed. {e}");
            }
        }
        for tab in &mut self.tabs.others {
            let result = if tab.dirty() {
                tab.backup.update(root, &tab.project)
            } else {
                tab.backup.clear()
            };
            if let Err(e) = result {
                self.status_message = format!("Autosave failed. {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxylayer_core::PixelBuffer;

    #[test]
    fn startup_opens_and_recovers_canvases_beyond_the_placeholder_limit() {
        let ctx = egui::Context::default();
        let placeholder = crate::startup_texture_limit(None, &ctx);
        let gpu = eframe::wgpu::Limits {
            max_texture_dimension_2d: 8192,
            ..Default::default()
        };
        let limit = crate::startup_texture_limit(Some(gpu), &ctx);
        assert_eq!((placeholder, limit), (2048, 8192));

        let tmp = tempfile::tempdir().unwrap();
        let wide = Project::from_image("Wide", PixelBuffer::new(2576, 4));
        let source = tmp.path().join("wide.oxy");
        ProjectFile::save_project(&wide, &source).unwrap();
        let mut app = OxyLayerApp::new(None);
        app.open_path(&source, limit);
        assert_eq!(app.snapshot(), wide);

        let root = tmp.path().join("recovery");
        fs::create_dir(&root).unwrap();
        let mut backup = Backup::default();
        backup.update(&root, &wide).unwrap();
        backup.slot.as_mut().unwrap().finish().unwrap();
        drop(backup);
        let mut app = OxyLayerApp::new(None);
        let error = app.start_recovery(root.clone(), placeholder).unwrap_err();
        assert!(error.contains("kept on disk"));
        app.start_recovery(root, limit).unwrap();
        assert_eq!(app.snapshot(), wide);
        assert!(app.backup.recovered);
    }

    #[test]
    fn crash_copy_respects_live_locks_and_reopens_without_overwriting_the_source() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("recovery");
        fs::create_dir(&root).unwrap();
        let source = tmp.path().join("original.oxy");
        let old = Project::from_image("Example", PixelBuffer::new(4, 4));
        ProjectFile::save_project(&old, &source).unwrap();
        let mut changed = old.clone();
        changed.effects.color_adjustments.invert = true;
        let mut backup = Backup::default();
        backup.update(&root, &changed).unwrap();
        let slot = backup.slot.as_mut().unwrap();
        slot.finish().unwrap();
        let recovery = slot.path.clone();
        let mut app = OxyLayerApp::new(None);
        app.start_recovery(root.clone(), 4096).unwrap();
        assert!(app.tabs.others.is_empty());
        drop(backup);
        app.start_recovery(root, 4096).unwrap();
        assert_eq!(app.snapshot(), changed);
        assert!(app.has_unsaved_changes());
        assert!(app.backup.recovered && app.project_path.is_none());
        assert_eq!(ProjectFile::load_project(&source).unwrap(), old);
        app.backup.clear().unwrap();
        assert!(!recovery.exists());
        assert!(app.has_unsaved_changes());
    }

    #[test]
    fn pending_write_cannot_resurrect_a_discarded_project() {
        let root = tempfile::tempdir().unwrap();
        let mut backup = Backup::default();
        backup
            .update(
                root.path(),
                &Project::from_image("Pending", PixelBuffer::new(16, 8)),
            )
            .unwrap();
        backup.clear().unwrap();
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }
}
