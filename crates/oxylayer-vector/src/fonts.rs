//! Project references are PostScript names. Never interpret project data as a file path.
use fontdb::{Database, ID};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, OnceLock},
};

pub struct Typeface {
    pub name: String,
    pub family: String,
    pub weight: u16,
    pub width: String,
    pub slant: &'static str,
    id: ID,
}

struct Library {
    db: Database,
    faces: Vec<Typeface>,
}

fn library() -> &'static Library {
    static LIBRARY: OnceLock<Library> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        let mut db = Database::new();
        db.load_system_fonts();
        let mut faces: Vec<_> = db
            .faces()
            .filter_map(|face| {
                let name = face.post_script_name.clone();
                if name.is_empty() || name.len() > 256 {
                    return None;
                }
                Some(Typeface {
                    name,
                    family: face.families.first()?.0.clone(),
                    weight: face.weight.0,
                    width: match face.stretch {
                        fontdb::Stretch::Normal => String::new(),
                        other => format!(" {other:?}"),
                    },
                    slant: match face.style {
                        fontdb::Style::Normal => "",
                        fontdb::Style::Italic => "Italic",
                        fontdb::Style::Oblique => "Oblique",
                    },
                    id: face.id,
                })
            })
            .collect();
        faces.sort_by_cached_key(|f| (f.family.to_lowercase(), f.weight, f.slant, f.name.clone()));
        let mut seen = std::collections::HashSet::new();
        faces.retain(|f| seen.insert(f.name.clone()));
        Library { db, faces }
    })
}

pub fn system_fonts() -> &'static [Typeface] {
    &library().faces
}

#[derive(Clone)]
pub(crate) struct FontData {
    pub bytes: Arc<[u8]>,
    pub index: u32,
}

pub(crate) fn resolve(name: &str) -> Option<FontData> {
    // Keep a small working set of immutable font data across layout and painting.
    static CACHE: Mutex<VecDeque<(ID, Option<FontData>)>> = Mutex::new(VecDeque::new());
    let lib = library();
    let id = lib.faces.iter().find(|f| f.name == name)?.id;
    let mut cache = CACHE.lock().ok()?;
    if let Some(i) = cache.iter().position(|(key, _)| *key == id) {
        let entry = cache.remove(i)?;
        cache.push_front(entry.clone());
        return entry.1;
    }
    let data = lib
        .db
        .with_face_data(id, |bytes, index| {
            let face = ttf_parser::Face::parse(bytes, index).ok()?;
            let tables = face.tables();
            if tables.glyf.is_none() && tables.cff.is_none() && tables.cff2.is_none() {
                return None;
            }
            harfrust::FontRef::from_index(bytes, index).ok()?;
            Some(FontData {
                bytes: Arc::from(bytes),
                index,
            })
        })
        .flatten();
    cache.push_front((id, data.clone()));
    while cache.len() > 1
        && (cache.len() > 24
            || cache
                .iter()
                .filter_map(|(_, d)| d.as_ref())
                .map(|d| d.bytes.len())
                .sum::<usize>()
                > 64 * 1024 * 1024)
    {
        cache.pop_back();
    }
    data
}
