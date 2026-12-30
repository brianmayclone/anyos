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
