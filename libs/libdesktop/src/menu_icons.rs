//! Menu commands share names from the system icon pack. An explicit name
//! travels with the caption, leaving IDs, flags and the tab before keys intact.
//! Older senders supply only a caption, which must match a whole command.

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

const COMMANDS: &[(&str, &str)] = &[
    ("New", "file-plus"),
    ("New File", "file-plus"),
    ("New Folder", "folder-plus"),
    ("New Window", "square-plus"),
    ("New Tab", "square-plus"),
    ("Open", "folder-open"),
    ("Open File", "folder-open"),
    ("Open Folder", "folder-open"),
    ("Save", "device-floppy"),
    ("Save As", "device-floppy"),
    ("Save All", "device-floppy"),
    ("Print", "printer"),
    ("Export", "file-export"),
    ("Import", "file-import"),
    ("Close", "x"),
    ("Close Tab", "x"),
    ("Close Window", "x"),
    ("Cut", "cut"),
    ("Copy", "copy"),
    ("Paste", "clipboard"),
    ("Delete", "trash"),
    ("Copy text", "copy"),
    ("Rename", "edit"),
    ("Duplicate", "copy"),
    ("Undo", "arrow-back-up"),
    ("Redo", "arrow-forward-up"),
    ("Select All", "select-all"),
    ("Find", "search"),
    ("Search", "search"),
    ("Replace", "replace"),
    ("Zoom In", "zoom-in"),
    ("Zoom Out", "zoom-out"),
    ("Actual Size", "zoom-reset"),
    ("Back", "arrow-left"),
    ("Forward", "arrow-right"),
    ("Up", "arrow-up"),
    ("Refresh", "refresh"),
    ("Reload", "refresh"),
    ("Trash", "trash"),
    ("List", "list"),
    ("Icons", "layout-grid"),
    ("Compact view", "layout-list"),
    ("Copy to folder", "copy"),
    ("Move to folder", "folder-symlink"),
    ("Add folder to Favorites", "folder-star"),
    ("Properties", "info-circle"),
    ("Show Hidden Files", "eye"),
    ("Copy Path", "copy"),
    ("Split horizontally", "layout-rows"),
    ("Split vertically", "layout-columns"),
    ("Close pane", "x"),
    ("Rename Tab", "edit"),
    ("Larger text", "zoom-in"),
    ("Smaller text", "zoom-out"),
    ("Open With", "external-link"),
    ("Share With", "share"),
    ("Open in New Tab", "square-plus"),
    ("Open in New Window", "external-link"),
    ("Add to Dock", "pin"),
    ("Remove from Favorites", "star-off"),
    ("Show Package Contents", "package"),
    ("Move to Trash", "trash"),
    ("Copy to Folder...", "copy"),
    ("Delete Permanently", "trash-x"),
    ("Delete Selected", "trash"),
    ("Delete Folder", "folder-minus"),
    ("Upload", "upload"),
    ("Download", "download"),
    ("View Source", "code"),
    ("Columns", "columns"),
    ("Filters", "filter"),
    ("Address Book", "address-book"),
    ("Reply", "arrow-back-up"),
    ("Reply All", "corner-up-left"),
    ("Send", "send"),
    ("Archive", "archive"),
    ("Contacts", "address-book"),
    ("Settings", "settings"),
    ("Preferences", "settings"),
    ("Help", "help"),
    ("About", "info-circle"),
    ("Hide", "eye-off"),
    ("Quit", "logout"),
    ("About anyOS", "info-circle"),
    ("System Settings...", "settings"),
    ("Notifications...", "bell"),
    ("Tile Windows", "layout-grid"),
    ("Lock", "lock"),
    ("Log Out", "logout"),
    ("Sleep", "moon"),
    ("Restart", "refresh"),
    ("Shut Down", "power"),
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
