//! Geometry and text flow for the Store's detail page. The caller passes the
//! width left after the sidebar and scrollbar, and measures text in its own font.
use alloc::{string::String, vec::Vec};

pub struct Layout {
    pub x: i32,
    pub inner: u32,
    pub left: u32,
    pub right: u32,
    pub right_x: i32,
    pub split: bool,
    pub compact: bool,
    pub icon: u32,
    pub image_h: u32,
}

// Round only the larger column. The smaller one gets every remaining pixel.
fn golden(width: u32) -> u32 {
    (width * 618 + 500) / 1000
}

impl Layout {
    pub fn new(w: u32) -> Self {
        let (margin, gap, icon) = match w {
            0..=525 => (13, 21, 96),
            526..=799 => (21, 21, 104),
            _ => (34, 34, 112),
        };
        let inner = w.saturating_sub(2 * margin).min(1152);
        let x = ((w - inner) / 2) as i32;
        let columns = inner.saturating_sub(gap);
        let main = golden(columns);
        let side = columns - main;
        let split = side >= 245;
        let (left, right, right_x) = if split {
            (main, side, x + (main + gap) as i32)
        } else {
            (inner, inner, x)
        };
        Self {
            x,
            inner,
            left,
            right,
            right_x,
            split,
            compact: inner < 500,
            icon,
            image_h: golden(left),
        }
    }
}

/// Preserve paragraph breaks, including empty lines. On each pass inspect at
/// most one readable line, even for an unbroken URL or a very long CJK string.
/// If one glyph exceeds the column, emit it alone so the loop always advances.
pub fn wrap(text: &str, width: u32, measure: impl Fn(&str) -> u32) -> Vec<String> {
    const LIMIT: usize = 75;
    let mut lines = Vec::new();
    if text.is_empty() {
        return lines;
    }
    for paragraph in text.split('\n') {
        let mut rest = paragraph.trim();
        if rest.is_empty() {
            lines.push(String::new());
            continue;
        }
        while !rest.is_empty() {
            let mut offsets = [0; LIMIT + 1];
            let mut count = 0;
            for (at, ch) in rest.char_indices().take(LIMIT) {
                count += 1;
                offsets[count] = at + ch.len_utf8();
            }
            // Try the whole candidate first, then bisect at character boundaries.
            let mut end = offsets[count];
            if measure(&rest[..end]) > width {
                let (mut lo, mut hi) = (1, count);
                while hi > lo + 1 {
                    let mid = (lo + hi) / 2;
                    if measure(&rest[..offsets[mid]]) <= width {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                end = offsets[lo];
            }
            if end < rest.len() && !rest[end..].starts_with(char::is_whitespace) {
                if let Some(space) = rest[..end].rfind(char::is_whitespace) {
                    end = space;
                }
            }
            lines.push(rest[..end].trim_end().into());
            rest = rest[end..].trim_start();
        }
    }
    lines
}

/// Drop only the Debian revision from a long package version. Preserve
/// upstream prerelease suffixes and keep the original string for the tooltip.
pub fn short_version(version: &str, debian: bool) -> &str {
    if debian && version.len() > 15 {
        if let Some((upstream, revision)) = version.rsplit_once('-') {
            if revision.starts_with(|c: char| c.is_ascii_digit()) && !upstream.is_empty() {
                return upstream;
            }
        }
    }
    version
}

/// Keep the installed version visible even when the index is older.
/// Empty values are omitted by the information panel.
pub fn version_rows<'a>(
    installed: Option<&'a str>,
    offered: &'a str,
    update: bool,
) -> [(&'static str, &'a str); 2] {
    match installed {
        Some(local) if update => [("Installed", local), ("Available", offered)],
        Some(local) => [("Version", local), ("", "")],
        None => [("Version", offered), ("", "")],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    #[test]
    fn version_labels_distinguish_installed_and_offered_releases() {
        assert_eq!(version_rows(Some("2"), "1", false)[0], ("Version", "2"));
        assert_eq!(version_rows(Some("2"), "3", true), [("Installed", "2"), ("Available", "3")]);
        assert_eq!(version_rows(Some(""), "3", true)[1], ("Available", "3"));
        assert_eq!(version_rows(None, "2", false)[0], ("Version", "2"));
    }

    #[test]
    fn compact_versions_preserve_prerelease_labels() {
        assert_eq!(short_version("140.12.0esr-1~deb12u1", true), "140.12.0esr");
        assert_eq!(short_version("2.0.0-beta-1~deb12u3", true), "2.0.0-beta");
        assert_eq!(
            short_version("2026-09-17-release", false),
            "2026-09-17-release"
        );
        assert_eq!(short_version("0.2.2-beta", true), "0.2.2-beta");
    }

    #[test]
    fn columns_fill_the_page_and_images_keep_their_ratio() {
        for w in 296..=2000 {
            let l = Layout::new(w);
            let margin = if w < 526 {
                13
            } else if w < 800 {
                21
            } else {
                34
            };
            let gap = if w < 800 { 21 } else { 34 };
            assert_eq!(l.inner, (w - 2 * margin).min(1152));
            assert_eq!(l.compact, l.inner < 500);
            assert!((96..=112).contains(&l.icon));
            assert_eq!(l.x as u32, (w - l.inner) / 2);
            assert_eq!(l.right_x + l.right as i32, l.x + l.inner as i32);
            assert!((l.image_h * 1000).abs_diff(l.left * 618) <= 500);
            assert_eq!(l.split, (l.inner - gap) * 382 >= 244_501);
            if l.split {
                assert!(l.right >= 245);
                assert_eq!(l.left + gap + l.right, l.inner);
                assert!((l.left * 1000).abs_diff((l.inner - gap) * 618) <= 500);
            } else {
                assert_eq!((l.left, l.right, l.right_x), (l.inner, l.inner, l.x));
            }
        }
    }

    #[test]
    fn golden_split_rounds_once() {
        // 640 usable pixels give the sidebar 244, 641 give it 245.
        assert!(!Layout::new(703).split);
        let first = Layout::new(704);
        assert!(first.split);
        assert_eq!((first.left, first.right, first.image_h), (396, 245, 245));
        let wide = Layout::new(1600);
        assert_eq!(
            (wide.x, wide.inner, wide.left, wide.right),
            (224, 1152, 691, 427)
        );
    }

    #[test]
    fn wrap_respects_words_breaks_and_missing_space() {
        let measure = |s: &str| s.chars().count() as u32;
        assert!(wrap("", 12, measure).is_empty());
        assert_eq!(
            wrap("  Eins zwei drei\r\n\nGrüße\n", 9, measure),
            ["Eins zwei", "drei", "", "Grüße", ""]
        );
        assert_eq!(wrap("ab cd ef", 4, measure), ["ab", "cd", "ef"]);
        assert_eq!(wrap("ab cd ef", 5, measure), ["ab cd", "ef"]);
        assert_eq!(wrap("ä語🙂", 0, measure), ["ä", "語", "🙂"]);
    }

    #[test]
    fn long_words_measure_only_bounded_utf8_prefixes() {
        let text = "ö語🙂".repeat(4096);
        for width in [1, 23, 1000] {
            let calls = Cell::new(0);
            let lines = wrap(&text, width, |value| {
                calls.set(calls.get() + 1);
                assert!(value.len() <= 75 * 4);
                value.chars().count() as u32
            });
            assert_eq!(lines.concat(), text);
            assert_eq!(
                lines.len(),
                text.chars().count().div_ceil(width.min(75) as usize)
            );
            assert!(calls.get() <= 8 * lines.len());
        }
    }
}
