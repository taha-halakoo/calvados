//! What the runtime areas need to know about the title (larp-hle's `runtime::Title`): its id,
//! store id and local-storage quota from `MicrosoftGame.Config`, and the folder its persistent
//! local storage lives in (the `S:` drive, `~/Games/calvados/drives/S`).

use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Clone, Default)]
pub struct Title {
    pub id: u32,
    pub store_id: String,
    pub storage: PathBuf,
    pub storage_bytes: u64,
}

fn element(text: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let start = text.find(&open)? + open.len();
    let end = start + text[start..].find(&format!("</{name}>"))?;
    Some(text[start..end].trim().to_owned())
}

/// The title, read once from its folder's `MicrosoftGame.Config` (case-insensitive name).
pub fn title() -> Title {
    static TITLE: OnceLock<Title> = OnceLock::new();
    TITLE
        .get_or_init(|| {
            let dir = crate::modules::title_dir();
            let config = std::fs::read_dir(&dir)
                .ok()
                .and_then(|rd| {
                    rd.flatten()
                        .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("MicrosoftGame.Config"))
                })
                .and_then(|e| std::fs::read_to_string(e.path()).ok())
                .unwrap_or_default();
            let storage = super::drives_root().join("S");
            let _ = std::fs::create_dir_all(&storage);
            Title {
                id: element(&config, "TitleId").and_then(|v| u32::from_str_radix(&v, 16).ok()).unwrap_or(0),
                store_id: element(&config, "StoreId").unwrap_or_default(),
                storage,
                storage_bytes: element(&config, "SizeMB").and_then(|v| v.parse::<u64>().ok()).unwrap_or(1024) << 20,
            }
        })
        .clone()
}

impl Title {
    /// Where the user's game saves are kept (XGameSave): beside persistent local storage,
    /// `~/Games/calvados/drives/saves`.
    pub fn saves(&self) -> PathBuf {
        self.storage.with_file_name("saves")
    }
}

/// The drive a host folder is mounted as: persistent local storage is `S:`.
pub fn mount(_folder: &std::path::Path) -> Option<char> {
    Some('S')
}

/// The title image's base.
pub fn main_image() -> Option<usize> {
    crate::modules::all().into_iter().find(|m| !m.is_dll()).map(|m| m.m.base)
}

/// The path a mapped image was loaded from.
pub fn image_path(base: usize) -> Option<PathBuf> {
    crate::modules::by_base(base).map(|m| m.path.clone())
}

/// A language the user asked for instead of the system's (`CALVADOS_LANGUAGE`, e.g. `en-US`).
pub fn game_language_override() -> Option<String> {
    std::env::var("CALVADOS_LANGUAGE").ok()
}
