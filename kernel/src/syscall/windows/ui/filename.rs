//! OPENFILENAMEW filters and results. Offsets count UTF-16 code units.
extern crate alloc;
use alloc::{string::String, vec::Vec};

pub fn selected_path(path: &str, extension: &str) -> Option<String> {
    // Native dialogs use a 256-byte path buffer. Never accept clipped names.
    if !path.starts_with('/')
        || path.len() >= 256
        || path.contains(['\0', '\\', ':', '*', '?'])
        || path[1..]
            .split('/')
            .any(|part| matches!(part, "" | "." | ".."))
    {
        return None;
    }
    let mut result = String::from(path);
    if !extension.is_empty() && !path.rsplit('/').next()?.contains('.') {
        if extension.contains(['/', '\\', ':', '*', '?', '\0', '.']) {
            return None;
        }
        result.push('.');
        result.push_str(extension);
    }
    (result.len() < 256).then_some(result)
}

/// The extension for a name without one. A program that gives a default asks
/// for one, but the chosen file type goes first: "Word 97-2003" means .doc.
pub fn extension_of(filters: &[String], chosen: u32, default: &str) -> String {
    if default.is_empty() {
        return String::new();
    }
    (chosen as usize)
        .checked_sub(1)
        .and_then(|i| filters.get(i)?.split(';').next()?.trim().strip_prefix("*."))
        .filter(|ext| !ext.is_empty() && !ext.contains(['*', '?', '/', '\\', ':', '.']))
        .unwrap_or(default)
        .into()
}

pub fn offsets(path: &str) -> (u16, u16) {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    let start = path[..path.len() - name.len()].encode_utf16().count() as u16;
    let ext = name.rsplit_once('.').map_or(0, |(stem, _)| {
        start + stem.encode_utf16().count() as u16 + 1
    });
    (start, ext)
}

pub fn select_filter(path: &str, filters: &[String], current: u32) -> Option<u32> {
    // Several encodings can be offered for the same file type. Keep a
    // matching selection, otherwise choose the first explicit extension.
    let ext = path.rsplit('/').next()?.rsplit_once('.')?.1;
    let mut first = None;
    for (i, pattern) in filters.iter().enumerate() {
        if pattern.split(';').any(|p| {
            p.trim()
                .strip_prefix("*.")
                .is_some_and(|p| p.eq_ignore_ascii_case(ext))
        }) {
            let index = i as u32 + 1;
            if index == current {
                return Some(index);
            }
            first.get_or_insert(index);
        }
    }
    first
}

pub fn wide_bytes(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain(core::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// The extensions of all these filters, separated by commas. Empty, which shows
/// everything, if one of them does or is not just an extension.
pub fn extensions(filters: &[String]) -> String {
    let mut all: Vec<&str> = Vec::new();
    for pattern in filters.iter().flat_map(|f| f.split(';')).map(str::trim).filter(|p| !p.is_empty()) {
        match pattern.strip_prefix("*.") {
            Some(ext) if !ext.is_empty() && !ext.contains(['*', '?', ',']) && !ext.contains(char::is_control) => {
                if !all.iter().any(|known| known.eq_ignore_ascii_case(ext)) {
                    all.push(ext);
                }
            }
            _ => return String::new(),
        }
    }
    all.join(",")
}

/// The filters as the dialog takes them, see `DIALOG_FIELD` in libwxeui.
pub fn types(labels: &[String], filters: &[String]) -> String {
    let mut text = String::new();
    for (label, filter) in labels.iter().zip(filters) {
        let label = if label.trim().is_empty() { filter } else { label };
        text.extend(label.chars().map(|c| if c.is_control() { ' ' } else { c }));
        text.push('\x1d');
        text.push_str(&extensions(core::slice::from_ref(filter)));
        text.push('\x1e');
    }
    text
}

/// Several files as OFN_EXPLORER programs read them: the folder, each name and
/// an empty text. None if they are not in one folder.
pub fn many(paths: &[String]) -> Option<(Vec<u8>, u16)> {
    let cut = |path: &str| path.rfind(['/', '\\']);
    let at = cut(paths.first()?)?;
    let folder = &paths[0][..at];
    // The root keeps its separator.
    let shown = if folder.is_empty() || folder.ends_with(':') { &paths[0][..=at] } else { folder };
    let mut bytes = wide_bytes(shown);
    let first = u16::try_from(bytes.len() / 2).ok()?;
    for path in paths {
        if cut(path)? != at || &path[..at] != folder {
            return None;
        }
        bytes.extend(wide_bytes(&path[at + 1..]));
    }
    bytes.extend([0; 2]);
    Some((bytes, first))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| String::from(*s)).collect()
    }

    #[test]
    fn filters() {
        assert_eq!(extensions(&list(&["*.txt;*.LOG", "*.log; *.tar.gz"])), "txt,LOG,tar.gz");
        assert_eq!(extensions(&list(&["*.txt", "*.*"])), "");
        assert_eq!(extensions(&list(&["read*.txt"])), "");
        assert_eq!(extensions(&list(&["*.htm?"])), "");
        assert_eq!(extensions(&[]), "");
    }

    #[test]
    fn types_of_the_dialog() {
        let labels = list(&["Text\t(*.txt)", " ", "All"]);
        assert_eq!(types(&labels, &list(&["*.txt;*.log", "*.a", "*.*"])), "Text (*.txt)\x1dtxt,log\x1e*.a\x1da\x1eAll\x1d\x1e");
        assert_eq!(types(&[], &[]), "");
    }

    #[test]
    fn extension_of_the_type() {
        let word = list(&["*.docx", "*.doc;*.dot", "*.*", "*.tar.gz"]);
        for (chosen, expected) in [(1, "docx"), (2, "doc"), (3, "docx"), (4, "docx"), (0, "docx"), (9, "docx")] {
            assert_eq!(extension_of(&word, chosen, "docx"), expected);
        }
        assert_eq!(extension_of(&word, 2, ""), "");
    }

    #[test]
    fn several_files() {
        let text = |b: Vec<u8>| -> String {
            char::decode_utf16(b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]]))).map(|c| c.unwrap()).collect()
        };
        let (bytes, first) = many(&list(&["C:\\Notes\\\u{e4}.txt", "C:\\Notes\\b"])).unwrap();
        assert_eq!((&*text(bytes), first), ("C:\\Notes\0\u{e4}.txt\0b\0\0", 9));
        let (bytes, first) = many(&list(&["C:\\a", "C:\\b"])).unwrap();
        assert_eq!((&*text(bytes), first), ("C:\\\0a\0b\0\0", 4));
        let (bytes, _) = many(&list(&["/Users/b/x", "/Users/b/y"])).unwrap();
        assert_eq!(&*text(bytes), "/Users/b\0x\0y\0\0");
        assert!(many(&list(&["C:\\a\\x", "C:\\b\\y"])).is_none());
    }
}
