//! Calvados Mods Manager (`~/Games/calvados/mods/`), controlled from the `F10` Control Center.
//!
//! Supports installing `.zip` archives, mod folders, `.dxil`/`.hlsl` shader overrides,
//! `bindings.ini` input presets, and loose game-file overrides. Enabled mods apply in
//! priority order:
//! - Loose files under `<mod>/files/<rel>` (or `<mod>/<rel>`) override `G:\<rel>` via
//!   `host::host_path` (zero overhead when no file mods are enabled via `HAS_FILE_OVERRIDES`).
//! - Prebuilt `.dxil` shaders under `<mod>/shaders/` sync into `~/Games/calvados/shader-replace/`
//!   so `larp-gpu::shader_replace` loads them cleanly.
//! - Input presets (`bindings.ini`) can be applied live into `host::mnk`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModKind {
    Files,
    Shaders,
    Bindings,
    Bundle,
}

impl ModKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Files => "Files",
            Self::Shaders => "Shaders",
            Self::Bindings => "Bindings",
            Self::Bundle => "Bundle",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ModEntry {
    pub id: String,
    pub name: String,
    pub kind: ModKind,
    pub enabled: bool,
    pub file_count: usize,
    pub dir: PathBuf,
}

struct ModStore {
    root: PathBuf,
    entries: Vec<ModEntry>,
    /// Case-insensitive relative game path (`lowercase/slash`) -> winning override host path.
    file_map: HashMap<String, PathBuf>,
}

static HAS_FILE_OVERRIDES: AtomicBool = AtomicBool::new(false);
static STORE: OnceLock<Mutex<ModStore>> = OnceLock::new();

/// Default mods directory (`~/Games/calvados/mods`).
pub fn mods_dir() -> PathBuf {
    crate::settings::data_dir().join("mods")
}

fn manifest_path(root: &Path) -> PathBuf {
    root.join("mods.ini")
}

fn store() -> &'static Mutex<ModStore> {
    STORE.get_or_init(|| {
        let root = mods_dir();
        let _ = fs::create_dir_all(&root);
        let mut ms = ModStore {
            root,
            entries: Vec::new(),
            file_map: HashMap::new(),
        };
        ms.rescan_inner();
        Mutex::new(ms)
    })
}

/// Initializes the mods store at startup, syncing enabled shader mods before `shader_replace::open`.
pub fn init_early() {
    let (active, total, files, shaders) = {
        let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
        s.rescan_inner();
        let shaders = sync_shaders_inner(&s.entries);
        let active = s.entries.iter().filter(|m| m.enabled).count();
        (active, s.entries.len(), s.file_map.len(), shaders)
    };
    if total > 0 {
        eprintln!(
            "calvados: mods: {active}/{total} enabled ({files} file override(s), {shaders} shader override(s)) in {}",
            mods_dir().display()
        );
    }
}

/// Fast-path lookup called by `host::host_path` for `G:` / relative game files.
/// Returns `Some(override_path)` if an enabled mod overrides `rel`.
#[inline]
pub fn resolve_game_file(rel: &str) -> Option<PathBuf> {
    if !HAS_FILE_OVERRIDES.load(Ordering::Relaxed) {
        return None;
    }
    let key = rel.replace('\\', "/").trim_start_matches('/').to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    let s = store().lock().unwrap_or_else(|e| e.into_inner());
    s.file_map.get(&key).cloned()
}

pub fn list() -> Vec<ModEntry> {
    store().lock().unwrap_or_else(|e| e.into_inner()).entries.clone()
}

pub fn rescan() -> Vec<ModEntry> {
    let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
    s.rescan_inner();
    let _ = sync_shaders_inner(&s.entries);
    s.entries.clone()
}

pub fn set_enabled(id: &str, enabled: bool) -> Result<(), String> {
    let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
    let Some(entry) = s.entries.iter_mut().find(|m| m.id == id) else {
        return Err(format!("mod '{id}' not found"));
    };
    entry.enabled = enabled;
    let bindings_candidate = if enabled && entry.dir.join("bindings.ini").is_file() {
        Some(entry.dir.join("bindings.ini"))
    } else {
        None
    };
    s.rebuild_and_save();
    let _ = sync_shaders_inner(&s.entries);
    drop(s);
    if let Some(bp) = bindings_candidate
        && let Ok(text) = fs::read_to_string(&bp)
    {
        let _ = crate::host::mnk::save_bindings_text(&text);
    }
    Ok(())
}

pub fn move_up(id: &str) -> bool {
    let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
    let Some(idx) = s.entries.iter().position(|m| m.id == id) else { return false };
    if idx == 0 {
        return false;
    }
    s.entries.swap(idx - 1, idx);
    s.rebuild_and_save();
    let _ = sync_shaders_inner(&s.entries);
    true
}

pub fn move_down(id: &str) -> bool {
    let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
    let Some(idx) = s.entries.iter().position(|m| m.id == id) else { return false };
    if idx + 1 >= s.entries.len() {
        return false;
    }
    s.entries.swap(idx, idx + 1);
    s.rebuild_and_save();
    let _ = sync_shaders_inner(&s.entries);
    true
}

pub fn remove(id: &str) -> Result<(), String> {
    let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
    let Some(idx) = s.entries.iter().position(|m| m.id == id) else {
        return Err(format!("mod '{id}' not found"));
    };
    let dir = s.entries[idx].dir.clone();
    if dir.starts_with(&s.root) && dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("remove {}: {e}", dir.display()))?;
    }
    s.entries.remove(idx);
    s.rebuild_and_save();
    let _ = sync_shaders_inner(&s.entries);
    Ok(())
}

/// Installs a mod from a `.zip` archive, directory, `.dxil`/`.hlsl` shader, `.ini` preset,
/// or loose file into `~/Games/calvados/mods/` and enables it immediately.
pub fn install_from_path(src: &Path) -> Result<ModEntry, String> {
    let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
    install_into_store(&mut s, src)
}

fn sanitize_id(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch);
        } else if ch.is_whitespace() {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches(|c| c == '.' || c == '_');
    if trimmed.is_empty() { "mod".to_owned() } else { trimmed.to_owned() }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let from = entry.path();
        let to = dst.join(name);
        if from.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

fn install_into_store(s: &mut ModStore, src: &Path) -> Result<ModEntry, String> {
    if !src.exists() {
        return Err(format!("source does not exist: {}", src.display()));
    }
    let _ = fs::create_dir_all(&s.root);
    let stem = src
        .file_stem()
        .or_else(|| src.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("mod");
    let base_id = sanitize_id(stem);
    let mut id = base_id.clone();
    let mut suffix = 2u32;
    while s.root.join(&id).exists() {
        id = format!("{base_id}_{suffix}");
        suffix += 1;
    }
    let dest = s.root.join(&id);
    fs::create_dir_all(&dest).map_err(|e| format!("create {}: {e}", dest.display()))?;

    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if src.is_dir() {
        copy_dir_recursive(src, &dest).map_err(|e| format!("copy mod folder: {e}"))?;
    } else if ext == "zip" {
        let out = Command::new("/usr/bin/unzip")
            .args(["-o", "-q"])
            .arg(src)
            .arg("-d")
            .arg(&dest)
            .output()
            .map_err(|e| format!("run unzip: {e}"))?;
        if !out.status.success() {
            let _ = fs::remove_dir_all(&dest);
            return Err(format!("unzip failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        // Unwrap single top-level directory inside zip archives (excluding __MACOSX).
        unwrap_single_root(&dest);
    } else if matches!(ext.as_str(), "dxil" | "hlsl" | "cso") {
        let shaders = dest.join("shaders");
        fs::create_dir_all(&shaders).map_err(|e| e.to_string())?;
        let fname = src.file_name().ok_or("invalid filename")?;
        fs::copy(src, shaders.join(fname)).map_err(|e| format!("copy shader: {e}"))?;
    } else if ext == "ini" {
        fs::copy(src, dest.join("bindings.ini")).map_err(|e| format!("copy ini: {e}"))?;
    } else {
        let files = dest.join("files");
        fs::create_dir_all(&files).map_err(|e| e.to_string())?;
        let fname = src.file_name().ok_or("invalid filename")?;
        fs::copy(src, files.join(fname)).map_err(|e| format!("copy file: {e}"))?;
    }

    let (kind, file_count) = inspect_mod_dir(&dest);
    let entry = ModEntry {
        id: id.clone(),
        name: stem.replace('_', " "),
        kind,
        enabled: true,
        file_count,
        dir: dest,
    };
    s.entries.push(entry.clone());
    s.rebuild_and_save();
    let _ = sync_shaders_inner(&s.entries);
    Ok(entry)
}

fn unwrap_single_root(dir: &Path) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut children = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name == "__MACOSX" || name.starts_with('.') {
            let _ = fs::remove_dir_all(e.path());
            let _ = fs::remove_file(e.path());
            continue;
        }
        children.push(e.path());
    }
    if children.len() == 1 && children[0].is_dir() {
        let only = &children[0];
        let name = only.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !matches!(name, "files" | "shaders") {
            let tmp = dir.with_extension("calvados_unwrap_tmp");
            if fs::rename(only, &tmp).is_ok() {
                if let Ok(inner) = fs::read_dir(&tmp) {
                    for item in inner.flatten() {
                        let _ = fs::rename(item.path(), dir.join(item.file_name()));
                    }
                }
                let _ = fs::remove_dir_all(&tmp);
            }
        }
    }
}

fn walk_files(base: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "__MACOSX" {
            continue;
        }
        let p = entry.path();
        if p.is_dir() {
            walk_files(base, &p, out);
        } else if let Ok(rel) = p.strip_prefix(base) {
            let rel_s = rel.to_string_lossy().replace('\\', "/");
            out.push((rel_s, p));
        }
    }
}

fn inspect_mod_dir(dir: &Path) -> (ModKind, usize) {
    let mut all = Vec::new();
    walk_files(dir, dir, &mut all);
    let mut has_files = false;
    let mut has_shaders = false;
    let mut has_bindings = false;
    for (rel, _) in &all {
        let low = rel.to_ascii_lowercase();
        if low.ends_with(".dxil") || low.ends_with(".hlsl") || low.starts_with("shaders/") {
            has_shaders = true;
        } else if low == "bindings.ini" {
            has_bindings = true;
        } else if low != "mod.ini" && low != "readme.txt" && low != "readme.md" {
            has_files = true;
        }
    }
    let kinds = usize::from(has_files) + usize::from(has_shaders) + usize::from(has_bindings);
    let kind = if kinds > 1 {
        ModKind::Bundle
    } else if has_shaders {
        ModKind::Shaders
    } else if has_bindings {
        ModKind::Bindings
    } else {
        ModKind::Files
    };
    (kind, all.len())
}

impl ModStore {
    fn rescan_inner(&mut self) {
        let _ = fs::create_dir_all(&self.root);
        let mut order: Vec<(String, String, bool)> = Vec::new();
        if let Ok(text) = fs::read_to_string(manifest_path(&self.root)) {
            for line in text.lines() {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                let parts: Vec<&str> = t.split('|').collect();
                if parts.len() >= 2 {
                    let id = parts[0].trim().to_owned();
                    let enabled = matches!(parts[1].trim(), "1" | "true" | "on");
                    let name = parts.get(2).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| id.replace('_', " "));
                    order.push((id, name, enabled));
                }
            }
        }

        let mut seen = HashSet::new();
        let mut entries = Vec::new();
        for (id, name, enabled) in order {
            let dir = self.root.join(&id);
            if dir.is_dir() && seen.insert(id.clone()) {
                let (kind, file_count) = inspect_mod_dir(&dir);
                entries.push(ModEntry { id, name, kind, enabled, file_count, dir });
            }
        }

        // Auto-discover any new folders manually placed into `~/Games/calvados/mods/`.
        if let Ok(rd) = fs::read_dir(&self.root) {
            let mut extra: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir() && !p.file_name().and_then(|n| n.to_str()).unwrap_or("").starts_with('.'))
                .collect();
            extra.sort();
            for dir in extra {
                let Some(id) = dir.file_name().and_then(|n| n.to_str()).map(str::to_owned) else { continue };
                if seen.insert(id.clone()) {
                    let (kind, file_count) = inspect_mod_dir(&dir);
                    let name = id.replace('_', " ");
                    entries.push(ModEntry { id, name, kind, enabled: true, file_count, dir });
                }
            }
        }

        self.entries = entries;
        self.rebuild_and_save();
    }

    fn rebuild_and_save(&mut self) {
        self.file_map.clear();
        // Earlier entries in `self.entries` have higher priority (first match wins).
        for m in &self.entries {
            if !m.enabled {
                continue;
            }
            let files_dir = m.dir.join("files");
            if files_dir.is_dir() {
                let mut list = Vec::new();
                walk_files(&files_dir, &files_dir, &mut list);
                for (rel, full) in list {
                    self.file_map.entry(rel.to_ascii_lowercase()).or_insert(full);
                }
            } else {
                let mut list = Vec::new();
                walk_files(&m.dir, &m.dir, &mut list);
                for (rel, full) in list {
                    let low = rel.to_ascii_lowercase();
                    if low.starts_with("shaders/")
                        || low.ends_with(".dxil")
                        || low.ends_with(".hlsl")
                        || matches!(low.as_str(), "bindings.ini" | "mod.ini" | "readme.txt" | "readme.md")
                    {
                        continue;
                    }
                    self.file_map.entry(low).or_insert(full);
                }
            }
        }
        HAS_FILE_OVERRIDES.store(!self.file_map.is_empty(), Ordering::Relaxed);

        let mut buf = String::from("# Calvados Mods Manifest (priority order: top wins)\n# format: id|enabled|name\n");
        for m in &self.entries {
            buf.push_str(&format!("{}|{}|{}\n", m.id, if m.enabled { 1 } else { 0 }, m.name));
        }
        let _ = fs::write(manifest_path(&self.root), buf);
    }
}

/// Syncs `.dxil` shader overrides from enabled mods into `~/Games/calvados/shader-replace/`,
/// tracking managed filenames in `.mod-managed.txt` so disabling a mod cleans up only its files.
fn sync_shaders_inner(entries: &[ModEntry]) -> usize {
    let replace_dir = crate::settings::data_dir().join("shader-replace");
    let _ = fs::create_dir_all(&replace_dir);
    // Keep the tracker inside `mods/` (never inside `shader-replace/`, which `larp-gpu` scans strictly for `.dxil`).
    let _ = fs::remove_file(replace_dir.join(".mod-managed.txt"));
    let tracker = mods_dir().join(".shader-managed.txt");

    // Clean previously synced mod shaders before applying the active set.
    if let Ok(prev) = fs::read_to_string(&tracker) {
        for name in prev.lines().map(str::trim).filter(|s| !s.is_empty()) {
            let _ = fs::remove_file(replace_dir.join(name));
        }
    }

    let mut installed = Vec::new();
    let mut seen = HashSet::new();
    for m in entries {
        if !m.enabled {
            continue;
        }
        let mut all = Vec::new();
        walk_files(&m.dir, &m.dir, &mut all);
        for (_, full) in all {
            if full.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("dxil"))
                && let Some(fname) = full.file_name().and_then(|n| n.to_str()).map(str::to_owned)
                && seen.insert(fname.clone())
            {
                if fs::copy(&full, replace_dir.join(&fname)).is_ok() {
                    installed.push(fname);
                }
            }
        }
    }
    let _ = fs::write(&tracker, installed.join("\n"));
    installed.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_toggle_reorder_and_override_resolution() {
        let tmp = std::env::temp_dir().join(format!("calvados_mods_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let mods_root = tmp.join("mods");
        let src_a = tmp.join("src_mod_a");
        let src_b = tmp.join("src_mod_b");
        fs::create_dir_all(src_a.join("files/common/data")).unwrap();
        fs::create_dir_all(src_b.join("files/common/data")).unwrap();
        fs::write(src_a.join("files/common/data/handling.meta"), b"MOD_A").unwrap();
        fs::write(src_b.join("files/common/data/handling.meta"), b"MOD_B").unwrap();

        let mut st = ModStore {
            root: mods_root.clone(),
            entries: Vec::new(),
            file_map: HashMap::new(),
        };
        let a = install_into_store(&mut st, &src_a).expect("install A");
        let b = install_into_store(&mut st, &src_b).expect("install B");
        assert_eq!(a.kind, ModKind::Files);
        assert_eq!(st.entries.len(), 2);

        // Priority: A is first, so A wins.
        let win = st.file_map.get("common/data/handling.meta").unwrap();
        assert_eq!(fs::read(win).unwrap(), b"MOD_A");

        // Swap priority: B moves above A, so B wins.
        st.entries.swap(0, 1);
        st.rebuild_and_save();
        let win = st.file_map.get("common/data/handling.meta").unwrap();
        assert_eq!(fs::read(win).unwrap(), b"MOD_B");

        // Disable B -> A wins again.
        st.entries[0].enabled = false;
        st.rebuild_and_save();
        let win = st.file_map.get("common/data/handling.meta").unwrap();
        assert_eq!(fs::read(win).unwrap(), b"MOD_A");

        // Verify manifest reload preserves order & enabled flags.
        let mut st2 = ModStore {
            root: mods_root,
            entries: Vec::new(),
            file_map: HashMap::new(),
        };
        st2.rescan_inner();
        assert_eq!(st2.entries.len(), 2);
        assert_eq!(st2.entries[0].id, b.id);
        assert!(!st2.entries[0].enabled);
        assert_eq!(st2.entries[1].id, a.id);
        assert!(st2.entries[1].enabled);

        let _ = fs::remove_dir_all(&tmp);
    }
}
