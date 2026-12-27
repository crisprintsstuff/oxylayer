// Isolate the worker's on-disk preferences and recovery via XDG.
#![cfg(target_os = "linux")]
use eframe::egui::{self, epaint::ImageDelta, TextureId};
use oxylayer_core::PixelBuffer;
use oxylayer_io::{Project, ProjectFile};
use portal_wire::{read_frame, receive, send, Renderer, Request, API};
use std::{
    collections::HashSet,
    io::{self, BufReader},
    process::{Command, Stdio},
};

#[derive(Default)]
struct Sink {
    textures: HashSet<TextureId>,
    draws: usize,
}
impl Renderer for Sink {
    fn upload(&mut self, id: TextureId, d: ImageDelta) -> io::Result<()> {
        assert!(d.pos.is_none() || self.textures.contains(&id));
        self.textures.insert(id);
        Ok(())
    }
    fn draw(&mut self, _: egui::Rect, mesh: egui::Mesh) -> io::Result<()> {
        assert!(self.textures.contains(&mesh.texture_id));
        self.draws += 1;
        Ok(())
    }
    fn free(&mut self, id: TextureId) {
        self.textures.remove(&id);
    }
}

#[test]
fn editor_round_trip() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let startup = directory.path().join("wide.oxy");
    let dropped = directory.path().join("drop.oxy");
    let project = Project::from_image("Wide", PixelBuffer::new(2576, 4));
    ProjectFile::save_project(&project, &startup).unwrap();
    std::fs::copy(&startup, &dropped)?;

    let mut process = Command::new(env!("CARGO_BIN_EXE_oxylayer-tool"))
        .env("XDG_DATA_HOME", directory.path())
        .env("XDG_CACHE_HOME", directory.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = process.stdin.take().unwrap();
    let mut output = BufReader::new(process.stdout.take().unwrap());
    send(
        &mut input,
        &Request::Start {
            limit: 8192,
            gpu: true,
            files: vec![startup],
        },
    )?;
    let (api, version): (String, String) = receive(&mut output)?;
    assert_eq!(api, API);
    assert_eq!(version, env!("CARGO_PKG_VERSION"));
    let mut sink = Sink::default();
    for pass in 0..4 {
        let frame = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_max(
                egui::pos2(0., 48.),
                egui::pos2(1320., 900.),
            )),
            max_texture_side: Some(8192),
            ..Default::default()
        };
        let paths = if pass == 2 {
            vec![dropped.clone()]
        } else {
            vec![]
        };
        send(&mut input, &Request::Paint(Box::new(frame), paths))?;
        sink.draws = 0;
        read_frame(&mut output, &mut sink)?;
        if pass >= 2 {
            assert!(sink.draws > 0);
        }
    }
    for request in [Request::Idle, Request::Save, Request::Close] {
        send(&mut input, &request)?;
        assert!(receive::<bool>(&mut output)?);
    }
    assert!(process.wait()?.success());
    let data = directory.path().join("oxyportal/oxylayer");
    assert!(data.join("recovery").is_dir());
    assert!(!directory.path().join("oxylayer").exists());
    let prefs = std::fs::read(data.join("preferences.json"))?;
    let settings: serde_json::Value = serde_json::from_slice(&prefs)?;
    assert!(settings["gpu_arrange"].is_string());
    let recent = settings["recent_projects"].as_str().unwrap();
    assert!(recent.contains("wide.oxy"));
    assert!(recent.contains("drop.oxy"));
    Ok(())
}
