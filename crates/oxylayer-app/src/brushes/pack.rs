//! Versioned, self-contained brush sets. Validate the whole pack before
//! changing membership, adding presets or switching the browser's view.
use super::browser::{valid_label, Collection, View};
use super::{profile, usable, Entry, Library, Profile};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::File,
    io::{Read, Write},
    path::Path,
};

pub(super) const MAX_BRUSHES: usize = 64;
// Includes room for 64 full 256 x 256 masks encoded as JSON byte arrays.
const MAX_BYTES: u64 = 18 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Pack {
    oxylayer_brush_pack: u32,
    name: String,
    brushes: Vec<(String, Profile)>,
}

fn available(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut candidate = name.to_owned();
    let mut number = 1;
    while taken(&candidate) {
        number += 1;
        let suffix = format!(" ({number})");
        let base = name.chars().take(40 - suffix.len()).collect::<String>();
        candidate = format!("{}{suffix}", base.trim_end());
    }
    candidate
}

impl Pack {
    fn validate(&self) -> Result<(), String> {
        if self.oxylayer_brush_pack != 1 {
            return Err("Unsupported brush pack version.".into());
        }
        if !valid_label(&self.name) || !(1..=MAX_BRUSHES).contains(&self.brushes.len()) {
            return Err("A pack needs a name and 1 to 64 brushes.".into());
        }
        let mut names = HashSet::new();
        for (name, settings) in &self.brushes {
            if !valid_label(name) || !names.insert(name.to_lowercase()) || !usable(settings) {
                return Err("Invalid brush settings or duplicate name in pack.".into());
            }
        }
        Ok(())
    }
}

impl Library {
    pub(super) fn export_pack(&self, path: &Path, visible: &[usize]) -> Result<(), String> {
        let pack = Pack {
            oxylayer_brush_pack: 1,
            name: self.view_name().to_owned(),
            brushes: visible
                .iter()
                .map(|&i| {
                    let e = &self.entries[i];
                    (e.name.clone(), profile(&e.settings.0, e.settings.1))
                })
                .collect(),
        };
        pack.validate()?;
        let data = serde_json::to_vec(&pack).map_err(|e| e.to_string())?;
        oxylayer_io::write_atomic(path, |file| Ok(file.write_all(&data)?))
            .map_err(|e| e.to_string())
    }

    pub(super) fn import_pack(&mut self, path: &Path) -> Result<usize, String> {
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err("Brush packs cannot exceed 18 MiB.".into());
        }
        let pack: Pack =
            serde_json::from_slice(&bytes).map_err(|e| format!("Invalid brush pack. {e}"))?;
        pack.validate()?;
        let mut group = Collection::new(available(&pack.name, |n| {
            !self.can_name_collection(n, None)
        }));
        let before = self.entries.len();
        let mut taken: HashSet<_> = self.entries.iter().map(|e| e.name.to_lowercase()).collect();
        for (name, (brush, options)) in pack.brushes {
            let settings = profile(&brush, options);
            let resolved = if self.entries[..before]
                .iter()
                .any(|e| e.name == name && e.settings == settings)
            {
                name
            } else {
                let unique = available(&name, |n| taken.contains(&n.to_lowercase()));
                taken.insert(unique.to_lowercase());
                self.entries.push(Entry::new(&unique, settings));
                unique
            };
            group.members.insert(resolved);
        }
        let count = group.members.len();
        let index = self.groups.collections.len();
        self.groups.collections.push(group);
        self.browser.switch(View::Collection(index));
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn collisions_keep_both_settings_and_length_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("set.oxybrush");
        let (mut library, _, _) = Library::load(None);
        let original = library.entries[0].settings.clone();
        let long = "ä".repeat(40);
        library.entries.push(Entry::new(&long, original.clone()));
        let mut custom = library.entries[1].settings.clone();
        custom.1.pressure_midpoint = 35;
        custom.1.blend_mode = oxylayer_core::BlendMode::Multiply;
        let pack = Pack {
            oxylayer_brush_pack: 1,
            name: "Included".into(),
            brushes: vec![("round".into(), custom.clone()), (long, custom.clone())],
        };
        fs::write(&path, serde_json::to_vec(&pack).unwrap()).unwrap();
        assert_eq!(library.import_pack(&path).unwrap(), 2);
        assert_eq!(library.view_name(), "Included (2)");
        assert_eq!(library.entries[0].settings, original);
        let entries = &library.entries[library.factory_count + 1..];
        assert_eq!(entries[0].name, "round (2)");
        assert_eq!(entries[1].name.chars().count(), 40);
        assert!(entries.iter().all(|e| e.settings == custom));
    }

    #[test]
    fn invalid_pack_never_partially_imports_or_replaces_a_good_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.oxybrush");
        let (mut library, _, _) = Library::load(None);
        let first = library.entries[0].settings.clone();
        let pack = Pack {
            oxylayer_brush_pack: 1,
            name: "Set".into(),
            brushes: vec![("Valid".into(), first.clone()), ("Last".into(), first)],
        };
        let json = serde_json::to_value(&pack).unwrap();
        use serde_json::json;
        for (pointer, bad) in [
            ("/oxylayer_brush_pack", json!(2)),
            ("/brushes/1/0", json!("VALID")),
            ("/brushes/1/1/0/spacing", json!(0)),
            ("/brushes/1/1/1/pressure_midpoint", json!(99)),
            ("/brushes/1/1/1/blend_mode", json!("Dissolve")),
            (
                "/brushes/1/1/0/texture/mask",
                json!({"width":1,"height":1,"pixels":[0]}),
            ),
            (
                "/brushes/1/1/0/texture/mask",
                json!({"width":2,"height":1,"pixels":[255]}),
            ),
            ("/brushes", json!([])),
        ] {
            let mut invalid = json.clone();
            *invalid.pointer_mut(pointer).unwrap() = bad;
            fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
            assert!(library.import_pack(&path).is_err(), "{pointer}");
        }
        assert_eq!(library.entries.len(), library.factory_count);
        assert!(library.groups.collections.is_empty());
        assert_eq!(library.view_name(), "All brushes");
        File::create(&path).unwrap().set_len(MAX_BYTES + 1).unwrap();
        assert!(library.import_pack(&path).unwrap_err().contains("18 MiB"));
        fs::write(&path, "previous").unwrap();
        assert!(library.export_pack(&path, &[0; MAX_BRUSHES + 1]).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "previous");
    }
}
