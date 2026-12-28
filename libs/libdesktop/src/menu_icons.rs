//! Menu commands share names from the system icon pack. An explicit name
//! travels with the caption, leaving IDs, flags and the tab before keys intact.
//! Older senders supply only a caption, which must match a whole command.

/// Maximum number of bytes accepted by the desktop for one menu bar.
pub const MENU_BYTES: usize = 64 * 1024;

/// Never interpret a path supplied by a client as a desktop resource.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// A malformed or unavailable explicit icon still leaves the caption usable.
pub fn split(text: &str) -> (Option<&str>, &str) {
    match text.strip_prefix('@').and_then(|s| s.split_once('\x1f')) {
        Some((icon, caption)) => (Some(icon), caption),
        None => (None, text),
    }
}

// Only frequent, visually distinctive actions. Keep variations and switches plain.
const COMMANDS: &[(&str, &str)] = &[
    ("New", "file-plus"),
    ("New File", "file-plus"),
    ("New Folder", "folder-plus"),
    ("Open", "folder-open"),
    ("Open File", "folder-open"),
    ("Open Folder", "folder-open"),
    ("Save", "device-floppy"),
    ("Print", "printer"),
    ("Cut", "cut"),
    ("Copy", "copy"),
    ("Paste", "clipboard"),
    ("Delete", "trash"),
    ("Find", "search"),
    ("Search", "search"),
    ("Move to Trash", "trash"),
    ("Reply", "arrow-back-up"),
    ("Send", "send"),
    ("Settings", "settings"),
    ("Preferences", "settings"),
    ("System Settings...", "settings"),
    ("Shut Down", "power"),
    ("Share", "share"),
];

fn command(s: &str) -> &str {
    s.strip_suffix("...")
        .or_else(|| s.strip_suffix('…'))
        .map(str::trim_end)
        .unwrap_or(s)
}

/// Ambiguous translations do not get a symbol. Explicit names always win.
pub fn resolve<'a>(
    text: &'a str,
    translate: impl Fn(&'static str) -> &'static str,
) -> Option<&'a str> {
    let (explicit, caption) = split(text);
    if let Some(name) = explicit {
        return valid_name(name).then_some(name);
    }
    let caption = command(caption);
    if caption.is_empty() {
        return None;
    }
    let mut found = None;
    for &(key, icon) in COMMANDS {
        if command(key) == caption || command(translate(key)) == caption {
            if found.is_some_and(|other| other != icon) {
                return None;
            }
            found = Some(icon);
        }
    }
    found
}

/// Keep one mask per distinct name, including misses, for the life of a menu.
/// The client supplies the renderer. Limit the work for untrusted menu data.
pub fn masks<'a>(
    captions: impl Iterator<Item = &'a str>,
    translate: impl Fn(&'static str) -> &'static str,
    mut load: impl FnMut(&str) -> Option<alloc::vec::Vec<u32>>,
) -> alloc::vec::Vec<Option<alloc::rc::Rc<[u32]>>> {
    use alloc::rc::Rc;
    let mut cache = alloc::collections::BTreeMap::<&str, Option<Rc<[u32]>>>::new();
    captions
        .map(|text| {
            let name = resolve(text, &translate)?;
            if let Some(icon) = cache.get(name) {
                return icon.clone();
            }
            if cache.len() >= 128 {
                return None;
            }
            let icon = load(name).map(Rc::from);
            cache.insert(name, icon.clone());
            icon
        })
        .collect()
}
