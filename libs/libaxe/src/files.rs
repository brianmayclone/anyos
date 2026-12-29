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

/// The files of one app. Every change comes back as the text to add to the
/// record, which has to be stored before the file itself is touched.
#[derive(Default)]
pub struct Files {
    names: BTreeMap<String, String>,
    /// The places in small letters, and how many names each has. A computer
    /// that went off while a file got another name leaves two.
    places: BTreeMap<String, usize>,
}

impl Files {
    pub fn of(text: &str) -> Self {
        let mut files = Self::default();
        for (name, place) in read(text) {
            files.put(name, place);
        }
        files
    }

    fn put(&mut self, name: String, place: String) {
        self.take(&name);
        *self.places.entry(place.to_lowercase()).or_default() += 1;
        self.names.insert(name, place);
    }

    fn take(&mut self, name: &str) -> Option<()> {
        let place = self.names.remove(name)?.to_lowercase();
        if let Some(count) = self.places.get_mut(&place) {
            *count -= 1;
            if *count == 0 {
                self.places.remove(&place);
            }
        }
        Some(())
    }

    /// Name and place of each file.
    pub fn all(&self) -> impl Iterator<Item = (&str, &str)> {
        self.names.iter().map(|(name, place)| (name.as_str(), place.as_str()))
    }

    /// Where the file with this name is. `None` if it is not one of the app.
    pub fn place(&self, name: &str) -> Option<&str> {
        self.names.get(name).map(String::as_str)
    }

    /// Whether the app may change what is there. Capital letters do not
    /// matter on the drive.
    pub fn owns(&self, place: &str) -> bool {
        self.places.contains_key(&place.to_lowercase())
    }

    /// A new file. `None` if the name is taken or not allowed.
    pub fn add(&mut self, name: &str, place: &str) -> Option<String> {
        if place.is_empty() || self.names.contains_key(name) || self.owns(place) {
            return None;
        }
        let line = line(name, place)?;
        self.put(name.into(), place.into());
        Some(line)
    }

    /// The app calls a file differently, and it moves to `place`. A file of
    /// the app that had the new name before is replaced, as `rename` does.
    pub fn rename(&mut self, from: &str, to: &str, place: &str) -> Option<String> {
        let own = [self.place(from)?, self.place(to).unwrap_or("")];
        if place.is_empty() || self.owns(place) && !own.iter().any(|known| known.to_lowercase() == place.to_lowercase()) {
            return None;
        }
        // The new name first: a computer that goes off in between must not
        // leave the file without any.
        let mut lines = line(to, place)?;
        if from != to {
            lines.push_str(&line(from, "")?);
            self.take(from);
        }
        self.put(to.into(), place.into());
        Some(lines)
    }

    /// The file is gone, or no longer one of the app.
    pub fn remove(&mut self, name: &str) -> Option<String> {
        self.take(name)?;
        line(name, "")
    }

    /// The whole record without outdated lines.
    pub fn text(&self) -> String {
        let lines = self.all().filter_map(|(name, place)| line(name, place));
        core::iter::once(String::from(HEAD)).chain(lines).collect()
    }
}

/// What to call the file in attempt `n` if a name is taken: "a.jpg",
/// "a (1).jpg".
pub fn numbered(place: &str, n: u32) -> String {
    let start = place.rfind('/').map_or(0, |slash| slash + 1);
    let end = place[start..].rfind('.').filter(|dot| *dot > 0).map_or(place.len(), |dot| start + dot);
    if n == 0 { place.into() } else { format!("{} ({n}){}", &place[..end], &place[end..]) }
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

    /// The changes as they would be stored give the same files again.
    fn stored(files: &Files, text: &str) {
        assert_eq!(read(text), files.names);
        assert_eq!(read(&files.text()), files.names);
    }

    #[test]
    fn an_app_only_has_its_own_files() {
        let mut files = Files::default();
        let mut text = String::from(HEAD);
        text += &files.add("0/Pictures/a.jpg", "Pictures/a.jpg").unwrap();
        assert!(files.owns("pictures/A.JPG") && !files.owns("Pictures/b.jpg"));
        assert_eq!(files.place("0/Pictures/b.jpg"), None);
        // Neither a second file nor a second name for the same one
        assert_eq!(files.add("0/Pictures/a.jpg", "Pictures/c.jpg"), None);
        assert_eq!(files.add("0/Pictures/c.jpg", "Pictures/A.jpg"), None);
        assert_eq!(files.add("0/Pictures/c.jpg", ""), None);
        assert_eq!(files.remove("0/Pictures/c.jpg"), None);
        text += &files.remove("0/Pictures/a.jpg").unwrap();
        assert!(!files.owns("Pictures/a.jpg"));
        stored(&files, &text);
    }

    #[test]
    fn a_file_gets_another_name() {
        let mut files = Files::default();
        let mut text = String::from(HEAD);
        for name in ["a.part", "a.pdf", "b.pdf"] {
            text += &files.add(&format!("0/Download/{name}"), &format!("Downloads/{name}")).unwrap();
        }
        assert_eq!(files.rename("0/x", "0/y", "Downloads/y"), None, "not one of the app");
        assert_eq!(files.rename("0/Download/a.part", "0/Download/c.pdf", "Downloads/b.pdf"), None, "another file is there");
        assert_eq!(files.rename("0/Download/a.part", "0/../c.pdf", "Downloads/c.pdf"), None, "no such name");
        assert_eq!(files.all().count(), 3);
        let lines = files.rename("0/Download/a.part", "0/Download/a.pdf", "Downloads/a.pdf").unwrap();
        // Off after the first line: the file still has its new name.
        let half = format!("{text}{}", lines.split_inclusive('\n').next().unwrap());
        assert_eq!(read(&half)["0/Download/a.pdf"], "Downloads/a.pdf");
        text += &lines;
        assert_eq!(files.place("0/Download/a.part"), None);
        assert_eq!(files.all().count(), 2);
        text += &files.rename("0/Download/b.pdf", "0/Download/b.pdf", "Downloads/B.pdf").unwrap();
        assert_eq!(files.place("0/Download/b.pdf"), Some("Downloads/B.pdf"));
        stored(&files, &text);
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        for (place, second) in [
            ("Pictures/a.jpg", "Pictures/a (1).jpg"),
            ("Pictures/v1.2/a", "Pictures/v1.2/a (1)"),
            ("Pictures/.a", "Pictures/.a (1)"),
            ("a.tar.gz", "a.tar (1).gz"),
        ] {
            assert_eq!(numbered(place, 0), place);
            assert_eq!(numbered(place, 1), second);
        }
    }

    #[test]
    fn a_place_belongs_to_the_app_until_its_last_name_ends() {
        // The computer went off after the first line of a new name.
        let mut files = Files::of("AXE-FILES-1\n0/Music/a\tMusic/A\n0/Music/b\tMusic/A\n");
        assert!(files.owns("Music/a"));
        files.remove("0/Music/a");
        assert!(files.owns("Music/a"));
        files.remove("0/Music/b");
        assert!(!files.owns("Music/a"));
        files.add("0/Music/c", "Music/C").unwrap();
        files.rename("0/Music/c", "0/Music/d", "Music/D").unwrap();
        assert!(files.owns("music/d") && !files.owns("music/c"));
    }
}
