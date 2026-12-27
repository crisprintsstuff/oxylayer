//! Headless editor for OxyPortal. Reserve stdout exclusively for protocol frames.
#![forbid(unsafe_code)]
use eframe::{egui, App, Storage};
use oxylayer_app::OxyLayerApp;
use portal_wire::{receive, send, write_frame, Request, API};
use std::{
    collections::BTreeMap,
    io::{self, BufWriter},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Debug)]
struct DropPath(PathBuf);
impl egui::DroppedFile for DropPath {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[derive(Default)]
struct Preferences(BTreeMap<String, String>);
impl Storage for Preferences {
    fn get_string(&self, k: &str) -> Option<String> {
        self.0.get(k).cloned()
    }
    fn set_string(&mut self, k: &str, v: String) {
        self.0.insert(k.into(), v);
    }
    fn remove_string(&mut self, k: &str) {
        self.0.remove(k);
    }
    fn flush(&mut self) {}
}
fn main() -> io::Result<()> {
    let argument = std::env::args_os().nth(1);
    if argument.as_deref() == Some(std::ffi::OsStr::new("--license")) {
        print!("{}", include_str!("../../../LICENSE-MIT"));
        return Ok(());
    }
    if argument.as_deref() == Some(std::ffi::OsStr::new("--version")) {
        println!("OxyLayer {} portal-{API}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let mut r = io::stdin().lock();
    let mut w = BufWriter::with_capacity(128 * 1024, io::stdout().lock());
    let Request::Start { limit, gpu, files } = receive(&mut r)? else {
        return Err(io::Error::other("expected Start"));
    };
    let root = eframe::storage_dir("oxyportal/oxylayer")
        .ok_or_else(|| io::Error::other("missing preferences directory"))?;
    std::fs::create_dir_all(&root)?;
    let path = root.join("preferences.json");
    let mut prefs = Preferences(
        std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default(),
    );
    let ctx = egui::Context::default();
    ctx.add_font_provider(Arc::new(
        egui_system_font_provider::SystemFontProvider::new(),
    ));
    let mut app = OxyLayerApp::embedded(&prefs, gpu, limit, files);
    send(&mut w, &(API, env!("CARGO_PKG_VERSION")))?;
    while let Ok(request) = receive(&mut r) {
        match request {
            Request::Start { .. } => return Err(io::Error::other("already started")),
            Request::Paint(mut input, paths) => {
                input.dropped_files = paths
                    .into_iter()
                    .map(|p| Arc::new(DropPath(p)) as egui::DroppedFileHandle)
                    .collect();
                let output = ctx.run_ui(*input, |ui| app.draw(ui));
                write_frame(&mut w, &ctx, output)?;
            }
            Request::Idle => {
                app.background(&ctx);
                send(&mut w, &true)?;
            }
            Request::Save | Request::Close => {
                let close = matches!(request, Request::Close);
                let approved = !close || app.request_removal();
                app.save(&mut prefs);
                if let Err(e) = save(&prefs, &path) {
                    eprintln!("OxyLayer preferences: {e}");
                }
                send(&mut w, &approved)?;
                if close && approved {
                    break;
                }
            }
        }
    }
    Ok(())
}

fn save(prefs: &Preferences, path: &Path) -> io::Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    serde_json::to_writer(&mut file, &prefs.0)?;
    file.persist(path)?;
    Ok(())
}
