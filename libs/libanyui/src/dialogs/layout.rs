//! Dialog measurements are logical pixels. Only font measurements and icon
//! rasters cross into device pixels. Keep placement independent of the owner
//! application's DPI and of where the owner has been dragged.

extern crate alloc;
use alloc::string::String;
use alloc::vec::Vec;

// The title bar is added by the compositor outside the client rectangle.
const TITLE: u32 = 28;
const SIDE: u32 = 12;
const TOP: u32 = 9;
const BOTTOM: u32 = 10;

pub type WorkArea = (u32, u32, u32, u32);

pub fn available(area: WorkArea) -> (u32, u32) {
    // At very high DPI take the full height down to the dock and switch
    // the picker toolbar and footer to compact mode.
    let height = area.3.saturating_sub(TITLE);
    let margin = height.saturating_sub(194).min(TOP + BOTTOM);
    (area.2.saturating_sub(2 * SIDE), height - margin)
}

pub fn position(area: WorkArea, owner_center: (i32, i32), size: (u32, u32)) -> (i32, i32) {
    let (w, h) = available(area);
    let top = TOP.min(area.3.saturating_sub(h + TITLE));
    let place = |center: i32, length: u32, start: u32, span: u32| {
        let start = start as i32;
        (center - (length / 2) as i32).clamp(start, start + span.saturating_sub(length) as i32)
    };
    (
        place(owner_center.0, size.0, area.0 + SIDE, w),
        place(owner_center.1, size.1, area.1 + top, h),
    )
}

/// `out` also holds a NUL at the end. Never display one name in the field and
/// return a different, truncated path.
pub fn join_path(base: &[u8], name: &[u8], out: &mut [u8]) -> Option<usize> {
    let slash = !base.is_empty() && !base.ends_with(b"/");
    let start = base.len() + usize::from(slash);
    if name.is_empty() || name.contains(&0) || start + name.len() >= out.len() {
        return None;
    }
    out[..base.len()].copy_from_slice(base);
    if slash {
        out[base.len()] = b'/';
    }
    let end = start + name.len();
    out[start..end].copy_from_slice(name);
    out[end] = 0;
    Some(end)
}

/// Prefer the nearest ancestor. Exact duplicates keep the first visible place.
pub fn active_place<'a>(
    path: &[u8],
    places: impl Iterator<Item = (usize, &'a [u8])>,
) -> Option<usize> {
    let mut best = None;
    let mut best_len = 0;
    for (index, target) in places {
        if target.len() > best_len
            && (path == target || path.starts_with(target) && path.get(target.len()) == Some(&b'/'))
        {
            best = Some(index);
            best_len = target.len();
        }
    }
    best
}

/// Cells per row of a wrapping panel, at least one.
pub fn icon_columns(width: u32, padding: u32, cell: u32) -> usize {
    (width.saturating_sub(2 * padding) / cell).max(1) as usize
}

/// End a name that is too wide with an ellipsis.
pub fn shorten(text: &str, max_width: u32, measure: impl Fn(&str) -> u32) -> String {
    if measure(text) <= max_width {
        return String::from(text);
    }
    let mut short = String::new();
    for ch in text.chars() {
        short.push(ch);
        short.push('…');
        let fits = measure(&short) <= max_width;
        short.pop();
        if !fits {
            short.pop();
            break;
        }
    }
    short.push('…');
    short
}

/// Parts of a path bar from left to right: text, width and the length of the
/// path up to there. Ancestors that do not fit become one ellipsis with
/// length 0. The current folder always stays. `title` may give a path another
/// name than its folder has.
pub fn crumbs(
    path: &str,
    root: &str,
    width: u32,
    gap: u32,
    title: impl Fn(&str) -> Option<&str>,
    measure: impl Fn(&str) -> u32,
) -> Vec<(String, u32, usize)> {
    let mut parts = Vec::new();
    let mut path = path.trim_end_matches('/');
    let mut left = width;
    loop {
        let name = match path.rsplit_once('/') {
            Some((_, name)) => title(path).unwrap_or(name),
            None => root,
        };
        let w = measure(name);
        if parts.is_empty() && w > left {
            let name = shorten(name, left, &measure);
            let w = measure(&name);
            parts.push((name, w, path.len().max(1)));
            break;
        }
        // Leave room for the ellipsis as long as there are more ancestors.
        let reserve = if path.is_empty() { 0 } else { measure("…") + gap };
        if !parts.is_empty() && w + gap + reserve > left {
            if measure("…") + gap <= left {
                parts.push((String::from("…"), measure("…"), 0));
            }
            break;
        }
        left = left.saturating_sub(w + if parts.is_empty() { 0 } else { gap });
        parts.push((String::from(name), w, path.len().max(1)));
        let Some((parent, _)) = path.rsplit_once('/') else {
            break;
        };
        path = parent;
    }
    parts.reverse();
    parts
}

/// Wrap at spaces where possible, and only at UTF-8 boundaries for long
/// unbroken paths. Preserve explicit line breaks, including empty lines.
pub fn wrap(text: &str, max_width: u32, measure: impl Fn(&str) -> u32) -> Vec<u8> {
    let mut lines = Vec::new();
    for (index, paragraph) in text.split('\n').enumerate() {
        if index != 0 {
            lines.push(b'\n');
        }
        let mut rest = paragraph.strip_suffix('\r').unwrap_or(paragraph);
        if measure(rest) <= max_width {
            lines.extend_from_slice(rest.as_bytes());
            continue;
        }
        while !rest.is_empty() {
            let mut end = 0;
            let mut space = 0;
            for (offset, ch) in rest.char_indices() {
                let next = offset + ch.len_utf8();
                if offset > 0 && ch == ' ' {
                    space = offset;
                }
                if offset > 0 && measure(&rest[..next]) > max_width {
                    if space > 0 {
                        end = space;
                    }
                    break;
                }
                end = next;
            }
            lines.extend_from_slice(rest[..end].as_bytes());
            rest = rest[end..].trim_start_matches(' ');
            if !rest.is_empty() {
                lines.push(b'\n');
            }
        }
    }
    lines
}

/// Break one line of prose between words into at most `max_lines`. The last
/// line is shortened when more follows. `None` if that is no use: the text
/// has no words, or one of them is wider than a line, such as a path.
pub fn fill(
    text: &str,
    max_width: u32,
    max_lines: usize,
    measure: impl Fn(&str) -> u32,
) -> Option<String> {
    if max_lines < 2 || !text.contains(' ') || text.split(' ').any(|word| measure(word) > max_width) {
        return None;
    }
    let mut out = String::new();
    let mut rest = text;
    for number in 1..=max_lines {
        if number > 1 {
            out.push('\n');
        }
        if number == max_lines {
            out.push_str(&shorten(rest, max_width, &measure));
            break;
        }
        // Both ends of a line are found word by word.
        let mut end = 0;
        while end < rest.len() {
            let next = rest[end..]
                .char_indices()
                .skip(1)
                .find(|(_, ch)| *ch == ' ')
                .map_or(rest.len(), |(at, _)| end + at);
            if end > 0 && measure(&rest[..next]) > max_width {
                break;
            }
            end = next;
        }
        out.push_str(&rest[..end]);
        rest = rest[end..].trim_start_matches(' ');
        if rest.is_empty() {
            break;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_dialog_above_dock_even_for_offscreen_owners() {
        for area in [(0, 25, 1024, 669), (0, 25, 683, 413), (0, 25, 512, 285)] {
            let size = available(area);
            let xy = position(area, (900, 920), size);
            assert_eq!(xy, (12, 34));
            assert_eq!(xy.1 as u32 + size.1 + TITLE + BOTTOM, area.1 + area.3);
        }
        let tiny = (0, 25, 341, 157);
        assert_eq!(available(tiny).1, 129);
        assert_eq!(position(tiny, (900, 920), available(tiny)), (12, 25));
        let full = (0, 25, 1024, 669);
        assert_eq!(position(full, (-38, -20), (400, 180)), (12, 34));
        assert_eq!(position(full, (500, 300), (400, 180)), (300, 210));
    }

    #[test]
    fn honors_side_docks_and_hidden_menu() {
        let left = (74, 25, 950, 743);
        let right = (0, 25, 950, 743);
        assert_eq!(position(left, (0, 0), (400, 180)), (86, 34));
        assert_eq!(position(right, (990, 700), (400, 180)), (538, 550));
        assert_eq!(position((0, 0, 1024, 768), (0, 0), (400, 180)), (12, 9));
    }

    #[test]
    fn preserves_full_path_or_rejects_it() {
        let mut path = [0; 257];
        assert_eq!(join_path(b"/", b"tmp", &mut path), Some(4));
        assert_eq!(&path[..5], b"/tmp\0");
        assert_eq!(join_path(b"/tmp", &[b'x'; 251], &mut path), Some(256));
        assert_eq!(path[256], 0);
        assert_eq!(join_path(b"/tmp", &[b'x'; 252], &mut path), None);
        assert_eq!(join_path(b"/tmp", b"abc\0d", &mut path), None);
        let (folder, mut path) = ([b'/'; 900], [0; 1024]);
        assert_eq!(join_path(&folder, &[b'x'; 123], &mut path), Some(1023));
        assert_eq!(path[1023], 0);
        assert_eq!(join_path(&folder, &[b'x'; 124], &mut path), None);
    }

    #[test]
    fn only_nearest_location_active() {
        let places: [&[u8]; 5] = [
            b"/Applications/Notepad.app",
            b"/",
            b"/Applications",
            b"/Applications/Notepad.app",
            b"",
        ];
        let active = |path: &[u8]| active_place(path, places.iter().copied().enumerate());
        assert_eq!(active(b"/Applications/Notepad.app"), Some(0));
        assert_eq!(active(b"/Applications/Notepad.app/Resources"), Some(0));
        assert_eq!(active(b"/ApplicationsX"), None);
        assert_eq!(active(b"/"), Some(1));
    }

    #[test]
    fn path_bar_keeps_the_current_folder() {
        let width = |s: &str| s.chars().count() as u32;
        let text = |path: &str, w: u32| -> Vec<(String, usize)> {
            let parts = crumbs(path, "Computer", w, 2, |p| (p == "/Users/anna/Desktop").then_some("Schreibtisch"), width);
            let used: u32 = parts.iter().map(|p| p.1).sum::<u32>() + 2 * (parts.len() as u32 - 1);
            assert!(used <= w, "{path} {w}: {parts:?}");
            parts.into_iter().map(|p| (p.0, p.2)).collect()
        };
        let all = |v: &[(&str, usize)]| -> Vec<(String, usize)> {
            v.iter().map(|p| (p.0.into(), p.1)).collect()
        };
        assert_eq!(text("/", 40), all(&[("Computer", 1)]));
        assert_eq!(text("/a/bc", 40), all(&[("Computer", 1), ("a", 2), ("bc", 5)]));
        assert_eq!(text("/Users/anna/Bilder", 15), all(&[("…", 0), ("anna", 11), ("Bilder", 18)]));
        assert_eq!(text("/Users/Übersicht", 5), all(&[("Über…", 17)]));
        assert_eq!(text("/Users/anna/Desktop", 21), all(&[("…", 0), ("anna", 11), ("Schreibtisch", 19)]));
        assert_eq!(text("/Desktop", 40), all(&[("Computer", 1), ("Desktop", 8)]));
        for w in 4..60 {
            text("/Users/anna/Documents/Rechnungen", w);
        }
    }

    #[test]
    fn shortens_names_and_counts_columns() {
        let width = |s: &str| s.chars().count() as u32;
        assert_eq!(shorten("abcdef", 6, width), "abcdef");
        assert_eq!(shorten("äbcdefg", 4, width), "äbc…");
        assert_eq!(icon_columns(592, 8, 104), 5);
        assert_eq!(icon_columns(0, 8, 104), 1);
    }

    #[test]
    fn fills_lines_with_whole_words() {
        let width = |s: &str| s.chars().count() as u32;
        let fill = |text, w, n| fill(text, w, n, width);
        assert_eq!(fill("für alle da", 8, 3).as_deref(), Some("für alle\nda"));
        assert_eq!(fill("für alle da", 11, 3).as_deref(), Some("für alle da"));
        // More text than lines
        assert_eq!(fill("eins zwei drei vier", 6, 2).as_deref(), Some("eins\nzwei …"));
        // Paths and single words keep one line.
        assert_eq!(fill("/Users/anna/Documents x", 8, 3), None);
        assert_eq!(fill("Rechnungen", 4, 3), None);
        assert_eq!(fill("für alle da", 8, 1), None);
        for w in 4..20 {
            let text = fill("ein Satz mit äöü und mehr", w, 9).unwrap();
            assert!(text.split('\n').all(|line| width(line) <= w), "{w} {text}");
            assert_eq!(text.replace('\n', " "), "ein Satz mit äöü und mehr");
        }
    }

    #[test]
    fn wraps_at_words_and_unicode_boundaries() {
        let width = |s: &str| s.chars().count() as u32;
        assert_eq!(wrap("abc de\r\n\n1234", 5, width), b"abc\nde\n\n1234");
        assert_eq!(wrap("ü🌍π", 2, width), "ü🌍\nπ".as_bytes());
        assert_eq!(wrap("日本", 0, width), "日\n本".as_bytes());
    }
}
