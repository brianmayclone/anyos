//! Another name for a file whose name is taken.
use alloc::{format, string::String};

/// Units of UTF-16 that a name can have.
const LONGEST: usize = 255;

/// `Name (Linux).txt` for the first try, then `Name (Linux 2).txt`.
pub fn other(name: &str, tag: &str, number: u32) -> String {
    let mark = if number < 2 { format!(" ({tag})") } else { format!(" ({tag} {number})") };
    // The dot of a hidden file does not begin an ending.
    let (stem, end) = match name.rfind('.') {
        Some(at) if at > 0 && name.len() - at <= 17 && !name[at..].contains(' ') => name.split_at(at),
        _ => (name, ""),
    };
    let units = |text: &str| text.encode_utf16().count();
    let mut room = LONGEST.saturating_sub(units(&mark) + units(end));
    let cut = stem.char_indices().find(|(_, c)| {
        let fits = c.len_utf16() <= room;
        room = room.saturating_sub(c.len_utf16());
        !fits
    });
    format!("{}{mark}{end}", &stem[..cut.map_or(stem.len(), |(at, _)| at)])
}

/// Where a relative link in `folder` leads if that is outside of `top` and of
/// the other folders that move together, as a path below what contains `top`.
pub fn leaves(target: &str, folder: &str, top: &str) -> Option<String> {
    if target.starts_with('/') {
        return None;
    }
    let above = top.rsplit_once('/')?.0;
    let mut parts: alloc::vec::Vec<&str> = folder.split('/').skip(1).collect();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    let full = format!("/{}", parts.join("/"));
    let rest = full.strip_prefix(above)?;
    let first = rest.strip_prefix('/')?.split('/').next()?;
    let together = libuserdirs::FOLDERS.contains(&first) || full == top || full.strip_prefix(top).is_some_and(|rest| rest.starts_with('/'));
    (!together).then(|| rest.into())
}
