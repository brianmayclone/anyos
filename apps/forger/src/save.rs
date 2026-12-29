//! Files and directories for Forger worlds. The format module converts JSON,
//! while this module keeps old copies and replaces complete files.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::env;
use crate::physics::train::Train;

pub use libforger::snapshot::{
    fresh_world, HelperSnapshot, PlayerSnapshot, WorldSnapshot, WorldSummary,
};

#[path = "save/format.rs"]
mod format;
#[path = "save/fires.rs"]
mod fires;
#[path = "save/machines.rs"]
mod machines;
#[path = "save/charts.rs"]
mod charts;
#[path = "save/story.rs"]
mod story;
#[path = "save/lore.rs"]
mod lore;
#[path = "save/market.rs"]
mod market;
#[path = "save/science.rs"]
mod science;

pub fn data_root() -> String {
    let mut home_buf = [0u8; 256];
    let len = env::get("HOME", &mut home_buf);
    if len != u32::MAX && (len as usize) < home_buf.len() {
        if let Ok(home) = core::str::from_utf8(&home_buf[..len as usize]) {
            if !home.is_empty() {
                return format!("{}/.forger", home);
            }
        }
    }
    String::from("/Users/.forger")
}

pub fn mkdir_p(path: &str) {
    if path.is_empty() {
        return;
    }
    let mut built = String::new();
    if path.starts_with('/') {
        built.push('/');
    }
    for part in path.split('/') {
        if part.is_empty() {
            continue;
        }
        if !built.is_empty() && !built.ends_with('/') {
            built.push('/');
        }
        built.push_str(part);
        let _ = anyos_std::fs::mkdir(&built);
    }
}

pub fn load_world_summaries() -> Vec<WorldSummary> {
    let path = index_path();
    let Ok(text) = anyos_std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    format::read_index(&text)
}

pub fn create_world(name: &str, seed: u32, survival: bool) -> Option<WorldSummary> {
    let of = crate::land::Origin { seed, land: crate::land::NEWEST };
    let trains = crate::physics::train::Rails::at_the_station(&crate::world::World::with_land(seed, of.land));
    create(name, of, survival, trains, None)
}

pub fn create(name: &str, of: crate::land::Origin, survival: bool, trains: Vec<Train>, story: Option<crate::story::Story>) -> Option<WorldSummary> {
    let trimmed = name.trim();
    let display_name = if trimmed.is_empty() {
        anyos_std::i18n::t("New world")
    } else {
        trimmed
    };
    mkdir_p(&worlds_root());

    let existing = load_world_summaries();
    let id = unique_world_id(display_name, &existing);
    let summary = WorldSummary {
        id,
        name: String::from(display_name),
        seed: of.seed,
        land: of.land,
    };

    let mut snapshot = fresh_world(of.seed, of.land, survival);
    snapshot.summary = summary.clone();
    snapshot.trains = trains;
    snapshot.story = story;

    if !save_world_snapshot(&snapshot) {
        return None;
    }

    let mut updated = existing;
    updated.insert(0, summary.clone());
    save_world_index(&updated);
    Some(summary)
}

/// Delete a world with all that belongs to it. False if something is left;
/// the world stays in the list then and it can be tried again.
pub fn delete_world(id: &str) -> bool {
    let mut list = load_world_summaries();
    let Some(at) = list.iter().position(|w| w.id == id) else { return false };
    // Only files the game has made, whatever else lies there.
    let folder = world_dir_path(id);
    let mut files: Vec<String> = ["names.txt", "host.conf"].iter().map(|name| format!("{}/{}", folder, name)).collect();
    files.extend((1..format::FORMAT).map(|format| original_path(id, format)));
    // The last one, so the world can be played as long as it is there.
    files.push(world_file_path(id));
    for file in files {
        // Beside it is what an interrupted attempt to write left behind.
        if !crate::files::remove(&format!("{}.new", file)) || !crate::files::remove(&file) {
            anyos_std::println!("forger: could not delete {}", file);
            return false;
        }
    }
    // It stays if the player has put something into it.
    crate::files::remove(&folder);
    list.remove(at);
    save_world_index(&list)
}

pub(crate) fn original_path(id: &str, format: u32) -> String {
    format!("{}/world.format{}.json", world_dir_path(id), format)
}

/// Keep a world as an older game wrote it, once, before it is written anew.
fn keep_original(id: &str, version: u32, text: &str) -> bool {
    use anyos_std::fs;

    let path = original_path(id, version);
    match crate::files::read_optional(&path) {
        // A previous conversion may have kept an earlier revision. Never replace it.
        Ok(Some(copy)) => copy == text || format::read_world(id, &copy).is_some_and(|(v, _)| v == version),
        Ok(None) => fs::write_bytes(&path, text.as_bytes()).is_ok()
            && fs::read_to_string(&path).is_ok_and(|copy| copy == text),
        Err(()) => false,
    }
}

/// Leave damaged, newer or unbacked legacy worlds untouched.
pub fn load_world(id: &str) -> Option<WorldSnapshot> {
    let Ok(text) = anyos_std::fs::read_to_string(&world_file_path(id)) else {
        return None;
    };
    let (version, snapshot) = format::read_world(id, &text)?;
    if version < format::FORMAT && !keep_original(id, version, &text) {
        anyos_std::println!("forger: no copy of the old world {}", id);
        return None;
    }
    Some(snapshot)
}

pub fn save_world_snapshot(snapshot: &WorldSnapshot) -> bool {
    let world_dir = world_dir_path(&snapshot.summary.id);
    mkdir_p(&world_dir);
    let text = format::write_world(snapshot);
    crate::files::replace(&world_file_path(&snapshot.summary.id), text.as_bytes(), false)
}

fn save_world_index(items: &[WorldSummary]) -> bool {
    mkdir_p(&worlds_root());
    let text = format::write_index(items);
    crate::files::replace(&index_path(), text.as_bytes(), false)
}

fn worlds_root() -> String {
    format!("{}/worlds", data_root())
}

fn index_path() -> String {
    format!("{}/index.json", worlds_root())
}

fn world_dir_path(id: &str) -> String {
    format!("{}/{}", worlds_root(), id)
}

pub(crate) fn world_file_path(id: &str) -> String {
    format!("{}/world.json", world_dir_path(id))
}

fn unique_world_id(name: &str, existing: &[WorldSummary]) -> String {
    let mut base = slugify(name);
    if base.is_empty() {
        base = String::from("welt");
    }
    let mut candidate = base.clone();
    let mut suffix = 2u32;
    while existing.iter().any(|item| item.id == candidate) {
        candidate = format!("{}-{}", base, suffix);
        suffix += 1;
    }
    candidate
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in name.chars() {
        let mapped = if ch.is_ascii_alphanumeric() {
            ch.to_ascii_lowercase()
        } else if ch == ' ' || ch == '-' || ch == '_' {
            '-'
        } else {
            continue;
        };
        if mapped == '-' {
            if last_dash || out.is_empty() {
                continue;
            }
            last_dash = true;
        } else {
            last_dash = false;
        }
        out.push(mapped);
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}
