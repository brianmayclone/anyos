//! Which files in the folders of the user belong to an Android app, and what
//! the app calls them. `axe` lets an app open and change these without asking.
//!
//! The record is `apps/PACKAGE.files` in the store of the account, where the
//! app cannot reach it. The first line is `HEAD`, each other one a file: the
//! name in the app, a tab, the place. Both have no `/` in front. The name is
//! below `/data/media`, as in `0/Pictures/a.jpg` or `downloads/7-a.pdf`, the
//! place below the folder of the user, as in `Pictures/WhatsApp/a.jpg`.
//!
//! Lines are only added. A later one for the same name replaces the earlier
//! one, and one without a place ends it. Whoever moves a file writes the line
//! first: without the file it means nothing, the file without it is lost to
//! the app. A last line without its end was cut off and does not count. Who
//! adds to such a record starts with a line break.
use alloc::{collections::BTreeMap, format, string::String};

pub const HEAD: &str = "AXE-FILES-1\n";

pub fn record(store: &str, package: &str) -> String {
    format!("{store}/apps/{package}.files")
}

/// The line for a file, or for the end of its name if `place` is empty.
/// `None` for something that is no such path.
pub fn line(name: &str, place: &str) -> Option<String> {
    (good(name) && (place.is_empty() || good(place))).then(|| format!("{}\t{}\n", written(name), written(place)))
}

/// Name in the app and place, for all files in a record.
pub fn read(text: &str) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    let Some(text) = text.strip_prefix(HEAD) else { return files };
    for line in text.split_inclusive('\n').filter_map(|line| line.strip_suffix('\n')) {
        let Some((name, place)) = line.split_once('\t').and_then(|(name, place)| Some((plain(name)?, plain(place)?))) else { continue };
        if good(&name) && good(&place) {
            files.insert(name, place);
        } else if place.is_empty() {
            files.remove(&name);
        }
    }
    files
}

/// Below a folder, never out of it.
fn good(path: &str) -> bool {
    !path.contains('\0') && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

/// Without the characters that end a name or a line.
fn written(path: &str) -> String {
    path.replace('%', "%25").replace('\t', "%09").replace('\n', "%0A").replace('\r', "%0D")
}

fn plain(text: &str) -> Option<String> {
    // Two lines that ran into each other
    if text.contains('\t') {
        return None;
    }
    let mut parts = text.split('%');
    let mut out = String::from(parts.next()?);
    for part in parts {
        let c = match part.get(..2)? {
            "25" => '%',
            "09" => '\t',
            "0A" => '\n',
            "0D" => '\r',
            _ => return None,
        };
        out.push(c);
        out.push_str(&part[2..]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_comes_back() {
        for (name, place) in [
            ("0/Pictures/a.jpg", "Pictures/WhatsApp/a.jpg"),
            ("0/Download/100% \u{e4} \u{1f600}.pdf", "Downloads/App/100% \u{e4} \u{1f600} (Android).pdf"),
            ("downloads/7-a\tb\nc\r.txt", "Downloads/App/%09.txt"),
        ] {
            let text = format!("{HEAD}{}", line(name, place).unwrap());
            assert_eq!(text.lines().count(), 2);
            assert_eq!(read(&text).get(name).map(String::as_str), Some(place));
        }
    }

    #[test]
    fn the_last_line_of_a_name_counts() {
        let all = |lines: &[(&str, &str)]| {
            let text: String = lines.iter().map(|(name, place)| line(name, place).unwrap()).collect();
            read(&format!("{HEAD}{text}"))
        };
        let files = all(&[("0/a", "Pictures/a"), ("0/b", "Pictures/b"), ("0/a", "Pictures/a (2)"), ("0/b", "")]);
        assert_eq!(files.len(), 1);
        assert_eq!(files["0/a"], "Pictures/a (2)");
    }

    #[test]
    fn nothing_leads_out() {
        for bad in ["", "/a", "a/", "a//b", "../a", "a/..", "./a", "a\0"] {
            assert_eq!(line(bad, "Pictures/a"), None, "{bad:?}");
            assert_eq!(line("0/a", bad).is_some(), bad.is_empty(), "{bad:?}");
            assert!(read(&format!("{HEAD}0/a\t{bad}\n")).is_empty(), "{bad:?}");
        }
    }

    #[test]
    fn a_broken_record_gives_nothing_wrong() {
        let good = line("0/a", "Pictures/a").unwrap();
        assert!(read(&good).is_empty(), "no head");
        // The computer went off while the second line was written.
        for cut in ["0/b\tPic", "0/b", "0/b\tPictures/b"] {
            assert_eq!(read(&format!("{HEAD}{good}{cut}")).len(), 1, "{cut:?}");
        }
        let joined = read(&format!("{HEAD}0/b\tPic{good}{good}"));
        assert_eq!(joined.len(), 1);
        assert_eq!(joined["0/a"], "Pictures/a");
        for line in ["", "0/b", "0/b\t%4", "0/b\t%zz", "0/b\t%\u{e4}"] {
            assert_eq!(read(&format!("{HEAD}{line}\n{good}")).len(), 1, "{line:?}");
        }
    }
}
