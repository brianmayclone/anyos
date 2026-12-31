//! The tables IniFile and RemoveIniFile. Changes keep every other byte of the
//! file. A removal takes back what the installation has written, which the
//! receipt of the product records: entries and tags that were there before stay.
use super::{registry::expand, sequence::identifier, target_name, word, ComponentPaths, Streams};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Edit {
    /// Write the entry, or only if the key does not exist yet.
    Set,
    Create,
    /// Add to a list with commas, or take out of it.
    AddTag,
    RemoveTag,
    /// Remove the entry, or only with the value of an earlier `Set`.
    Remove,
    Undo,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Change {
    /// Windows path of the file
    pub path: String,
    pub section: String,
    pub key: String,
    pub value: String,
    pub edit: Edit,
}

impl Change {
    /// What a removal of the product does. None if there is nothing to undo.
    pub fn undone(&self) -> Option<Self> {
        let edit = match self.edit {
            Edit::Set | Edit::Create => Edit::Undo,
            Edit::AddTag => Edit::RemoveTag,
            _ => return None,
        };
        Some(Self { edit, ..self.clone() })
    }

    /// The new contents. None if the file is no list of single bytes. Text
    /// that already has the wanted entry does not change at all.
    pub fn apply(&self, text: &[u8]) -> Option<Vec<u8>> {
        if text.contains(&0) || text.starts_with(&[0xff, 0xfe]) || text.starts_with(&[0xfe, 0xff]) {
            return None;
        }
        let mut lines: Vec<Vec<u8>> = text.split_inclusive(|&c| c == b'\n').map(<[u8]>::to_vec).collect();
        let start = lines.iter().position(|line| section(line).is_some_and(|name| same(name, &self.section)));
        let end = start.map(|start| {
            let next = lines[start + 1..].iter().position(|line| section(line).is_some());
            next.map_or(lines.len(), |n| start + 1 + n)
        });
        let entry = start.zip(end).and_then(|(start, end)| {
            let found = |line: &Vec<u8>| entry(line).is_some_and(|(key, _)| same(key, &self.key));
            Some(start + 1 + lines[start + 1..end].iter().position(found)?)
        });
        // The text can have any code page, so values stay bytes.
        let old = entry.map(|at| self::entry(&lines[at]).unwrap().1.to_vec());
        let value = self.value.trim().as_bytes();
        let own = |tag: &[u8]| tag.trim_ascii().eq_ignore_ascii_case(value);
        let known = |list: &[u8]| list.split(|&c| c == b',').any(own);
        let line = |value: &[u8]| [self.key.as_bytes(), b"=", value, b"\r\n"].concat();
        let new = match (self.edit, old) {
            (Edit::Create, Some(_)) => return Some(text.into()),
            (Edit::Set, Some(old)) if old == value => return Some(text.into()),
            (Edit::AddTag, Some(old)) if known(&old) => return Some(text.into()),
            (Edit::AddTag, Some(mut old)) if !old.is_empty() => {
                if !old.ends_with(b",") {
                    old.push(b',');
                }
                old.extend_from_slice(value);
                Some(old)
            }
            (Edit::Set | Edit::Create | Edit::AddTag, _) => Some(self.value.as_bytes().to_vec()),
            (_, None) => return Some(text.into()),
            (Edit::RemoveTag, Some(old)) => {
                if !known(&old) {
                    return Some(text.into());
                }
                let rest: Vec<_> = old.split(|&c| c == b',').filter(|tag| !own(tag)).collect();
                let rest = rest.join(&b',').trim_ascii().to_vec();
                (!rest.is_empty()).then_some(rest)
            }
            (Edit::Undo, Some(old)) if old != value => return Some(text.into()),
            (Edit::Undo | Edit::Remove, Some(_)) => None,
        };
        match (new, entry, start.zip(end)) {
            (Some(value), Some(at), _) => lines[at] = line(&value),
            (Some(value), None, Some((start, mut end))) => {
                // In front of the blank lines that separate two sections.
                while end > start + 1 && lines[end - 1].trim_ascii().is_empty() {
                    end -= 1;
                }
                finish(&mut lines[end - 1]);
                lines.insert(end, line(&value));
            }
            (Some(value), None, None) => {
                if let Some(last) = lines.last_mut() {
                    finish(last);
                }
                lines.push([b"[", self.section.as_bytes(), b"]\r\n", &line(&value)].concat());
            }
            (None, Some(at), Some((start, end))) => {
                lines.remove(at);
                let empty = lines[start + 1..end - 1].iter().all(|line| line.trim_ascii().is_empty());
                if empty && self.edit != Edit::Remove {
                    lines.drain(start..end - 1);
                }
            }
            _ => return None,
        }
        Some(lines.concat())
    }
}

fn finish(line: &mut Vec<u8>) {
    if !line.ends_with(b"\n") {
        line.extend_from_slice(b"\r\n");
    }
}

fn same(name: &[u8], wanted: &str) -> bool {
    name.eq_ignore_ascii_case(wanted.trim().as_bytes())
}

fn section(line: &[u8]) -> Option<&[u8]> {
    let line = line.trim_ascii().strip_prefix(b"[")?;
    Some(line[..line.iter().position(|&c| c == b']')?].trim_ascii())
}

fn entry(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let line = line.trim_ascii();
    let at = line.iter().position(|&c| c == b'=')?;
    (!line.starts_with(b";")).then(|| (line[..at].trim_ascii(), line[at + 1..].trim_ascii()))
}

/// Changes of the active components in their order: first what the package
/// removes, then what it writes.
pub(super) fn plan(
    db: &Streams,
    pool: &[&str],
    paths: &ComponentPaths,
    names: &BTreeMap<&str, String>,
    components: &BTreeMap<&str, String>,
    files: &BTreeMap<&str, String>,
) -> Option<Vec<Change>> {
    let mut changes = Vec::new();
    for (table, removes) in [("!RemoveIniFile", true), ("!IniFile", false)] {
        let rows = db.get(table).map_or(&[][..], |t| &t[..]);
        let n = rows.len() / 16;
        if n > 4096 || rows.len() != n * 16 {
            return None;
        }
        let mut ids = BTreeSet::new();
        for r in 0..n {
            let raw = |column: usize| word(rows, 2 * (column * n + r));
            let text = |column: usize| pool.get(raw(column)?).copied();
            let id = text(0)?;
            if !identifier(id) || !ids.insert(id) {
                return None;
            }
            if !paths.get(text(7)?)?.2 {
                continue;
            }
            let edit = match (removes, raw(6)? ^ 0x8000) {
                (false, 0) => Edit::Set,
                (false, 1) => Edit::Create,
                (false, 3) => Edit::AddTag,
                (true, 2) => Edit::Remove,
                (true, 4) => Edit::RemoveTag,
                _ => return None,
            };
            let folder = match text(2)? {
                "" => "C:\\Windows\\",
                id => names.get(id)?,
            };
            let name = target_name(text(1)?, false)?;
            let formatted = |column| {
                let text = expand(text(column)?, files, names, components)?;
                (text.is_ascii() && text.len() < 2048 && !text.contains(|c: char| c.is_ascii_control())).then_some(text)
            };
            let change = Change {
                path: format!("{}\\{name}", folder.trim_end_matches('\\')),
                section: formatted(3)?,
                key: formatted(4)?,
                value: formatted(5)?,
                edit,
            };
            let tag = matches!(edit, Edit::AddTag | Edit::RemoveTag);
            if !folder.starts_with("C:\\")
                || folder.split('\\').any(|part| matches!(part, "." | ".."))
                || change.section.trim().is_empty()
                || change.section.contains(['[', ']'])
                || change.key.trim().is_empty()
                || change.key.contains('=')
                || change.key.starts_with(['[', ';'])
                || (tag && (change.value.trim().is_empty() || change.value.contains(',')))
            {
                return None;
            }
            changes.push(change);
        }
    }
    Some(changes)
}

/// The field of the receipt with one digit for each change of the package. A
/// `1` stands for a change that has an effect, which a removal takes back.
pub(super) const MARK: &str = "!Ini=";
pub(super) const MAX_MARK: usize = 1 + MARK.len() + 2 * 4096;

/// Tries all changes in their order on copies of the files. An action of the
/// package that writes the same entry in between belongs to the product too.
fn effects(changes: &[Change], mut read: impl FnMut(&str) -> Option<Vec<u8>>) -> Option<String> {
    let mut files = BTreeMap::new();
    let mut digits = String::new();
    for change in changes {
        let name = change.path.to_ascii_lowercase();
        if !files.contains_key(&name) {
            files.insert(name.clone(), read(&change.path)?);
        }
        let text = files.get_mut(&name)?;
        let new = change.apply(text)?;
        digits.push(if new != *text && change.undone().is_some() { '1' } else { '0' });
        *text = new;
    }
    Some(digits)
}

/// Splits the field off a stored selection, where it is the last one.
pub(super) fn split(stored: &str) -> (&str, Option<&str>) {
    match stored.rsplit_once(';') {
        Some((rest, field)) if field.starts_with(MARK) => {
            // `mark` has added an empty list of advertised features.
            let rest = rest.strip_suffix(';').filter(|local| !local.contains(';')).unwrap_or(rest);
            (rest, Some(&field[MARK.len()..]))
        }
        _ => (stored, None),
    }
}

/// What a removal has to do, the last change first.
pub(super) fn undo(changes: &[Change], digits: Option<&str>) -> Option<Vec<Change>> {
    let digits = digits.unwrap_or("").as_bytes();
    if digits.len() != changes.len() {
        // Without the field nobody knows what was there before.
        return digits.is_empty().then(Vec::new);
    }
    Some(changes.iter().zip(digits).rev().filter(|(_, d)| **d == b'1').filter_map(|(c, _)| c.undone()).collect())
}

/// The path on the drive and the text of a file, if there is one.
#[cfg(not(feature = "host"))]
fn load(drive: &str, path: &str) -> Option<(String, Option<Vec<u8>>)> {
    use super::transaction::{check, read};
    let path = format!("{drive}/{}", path.strip_prefix("C:\\")?.replace('\\', "/"));
    if anyos_std::fs::lstat(&path, &mut [0; 7]) != 0 {
        return Some((path, None));
    }
    check(&path, 0)?;
    let text = read(&path, 4 * 1024 * 1024)?;
    Some((path, Some(text)))
}

/// Adds the field for an installation to its selection.
#[cfg(not(feature = "host"))]
pub(super) fn record(selection: &mut String, drive: &str, changes: &[Change]) -> Option<()> {
    if !changes.is_empty() {
        let digits = effects(changes, |path| Some(load(drive, path)?.1.unwrap_or_default()))?;
        mark(selection, &digits);
    }
    Some(())
}

/// The field follows the two lists of features.
pub(super) fn mark(selection: &mut String, digits: &str) {
    if !selection.contains(';') {
        selection.push(';');
    }
    selection.push_str(&format!(";{MARK}{digits}"));
}

/// Changes that go back by themselves unless somebody keeps them. For those
/// after the files of a package, which must be undone before the files are.
#[cfg(not(feature = "host"))]
#[derive(Default)]
pub(super) struct Pending(pub Originals);

#[cfg(not(feature = "host"))]
impl Pending {
    pub fn keep(mut self) {
        self.0 = Originals::default();
    }
}

#[cfg(not(feature = "host"))]
impl Drop for Pending {
    fn drop(&mut self) {
        core::mem::take(&mut self.0).restore();
    }
}

/// Files as they were, so that a failure can bring them back.
#[cfg(not(feature = "host"))]
#[derive(Default)]
pub(super) struct Originals(Vec<(String, Option<Vec<u8>>)>, Vec<String>);

#[cfg(not(feature = "host"))]
impl Originals {
    /// Applies changes to files on the drive. None after a failure, which has
    /// left the file of this change alone.
    pub fn change(&mut self, drive: &str, change: &Change) -> Option<()> {
        use super::transaction::{check, Input};
        use anyos_std::fs;
        let (path, old) = load(drive, &change.path)?;
        let local = path.strip_prefix(drive)?.strip_prefix('/')?;
        let new = change.apply(old.as_deref().unwrap_or(&[]))?;
        if new == old.as_deref().unwrap_or(&[]) {
            return Some(());
        }
        if old.is_none() {
            let (parents, _) = local.rsplit_once('/')?;
            let mut folder = String::from(drive);
            for part in parents.split('/') {
                folder = format!("{folder}/{part}");
                if fs::lstat(&folder, &mut [0; 7]) != 0 {
                    (fs::mkdir(&folder) == 0).then_some(())?;
                    self.1.push(folder.clone());
                }
                check(&folder, 1)?;
            }
        }
        if !self.0.iter().any(|(known, _)| *known == path) {
            self.0.push((path.clone(), old.clone()));
        }
        if old.is_some() && fs::unlink(&path) != 0 {
            return None;
        }
        // Nothing is left of a file that only held entries of this product.
        if new.is_empty() {
            return Some(());
        }
        Input::Memory(&new).create(&path).ok()
    }

    pub fn restore(self) {
        use super::transaction::Input;
        use anyos_std::fs;
        for (path, old) in self.0.into_iter().rev() {
            let gone = fs::lstat(&path, &mut [0; 7]) != 0 || fs::unlink(&path) == 0;
            if !gone || old.is_some_and(|old| Input::Memory(&old).create(&path).is_err()) {
                fs::write(2, format!("[wxe-msi] could not bring back {path}\n").as_bytes());
            }
        }
        for folder in self.1.into_iter().rev() {
            fs::unlink(&folder);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample::database;
    use super::*;

    fn change(edit: Edit, section: &str, key: &str, value: &str) -> Change {
        Change { path: r"C:\a.ini".into(), section: section.into(), key: key.into(), value: value.into(), edit }
    }
    fn run(text: &str, edit: Edit, section: &str, key: &str, value: &str) -> String {
        String::from_utf8(change(edit, section, key, value).apply(text.as_bytes()).unwrap()).unwrap()
    }

    #[test]
    fn entries_change_and_the_rest_stays() {
        use Edit::*;
        let text = "; note\n[One]\nA=1\nList=x, y\n\n[Two]\r\nB = 2";
        assert_eq!(run(text, Set, "one", "a", "3"), "; note\n[One]\na=3\r\nList=x, y\n\n[Two]\r\nB = 2");
        assert_eq!(run(text, Create, "One", "A", "3"), text);
        assert_eq!(run(text, Create, "One", "C", "3"), "; note\n[One]\nA=1\nList=x, y\nC=3\r\n\n[Two]\r\nB = 2");
        assert_eq!(run(text, Set, "Two", "C", ""), "; note\n[One]\nA=1\nList=x, y\n\n[Two]\r\nB = 2\r\nC=\r\n");
        assert_eq!(run("A=1", Set, "New", "A", "2"), "A=1\r\n[New]\r\nA=2\r\n");
        assert_eq!(run("", Set, "New", "A", "2"), "[New]\r\nA=2\r\n");
        assert_eq!(run(text, AddTag, "One", "List", "Y"), text);
        assert_eq!(run(text, AddTag, "One", "List", "z"), "; note\n[One]\nA=1\nList=x, y,z\r\n\n[Two]\r\nB = 2");
        assert_eq!(run(text, RemoveTag, "One", "List", "x"), "; note\n[One]\nA=1\nList=y\r\n\n[Two]\r\nB = 2");
        assert_eq!(run("[One]\r\nList=x\r\n", RemoveTag, "One", "List", "x"), "");
        assert_eq!(run("[One]\r\nA=1\r\n", Remove, "One", "A", ""), "[One]\r\n");
        assert_eq!(run(text, Undo, "Two", "B", "2"), "; note\n[One]\nA=1\nList=x, y\n\n");
        assert_eq!(run(text, Undo, "Two", "B", "3"), text);
        assert_eq!(run(text, Remove, "Two", "A", ""), text);
        assert!(change(Set, "One", "A", "1").apply(b"\xff\xfe[\0").is_none());
    }

    #[test]
    fn a_removal_leaves_the_original_file() {
        let first = "[Other]\r\nKey=1\r\nList=a\r\n";
        let changes = [
            change(Edit::Set, "Mine", "A", "x"),
            change(Edit::Create, "Mine", "B", ""),
            change(Edit::AddTag, "Other", "List", "b"),
            change(Edit::Create, "Other", "Key", "2"),
        ];
        let mut text = first.as_bytes().to_vec();
        for change in &changes {
            text = change.apply(&text).unwrap();
        }
        assert_eq!(text, b"[Other]\r\nKey=1\r\nList=a,b\r\n[Mine]\r\nA=x\r\nB=\r\n");
        for change in changes.iter().rev().filter_map(Change::undone) {
            text = change.apply(&text).unwrap();
        }
        assert_eq!(text, first.as_bytes());
        assert!(change(Edit::Remove, "A", "B", "").undone().is_none());
    }

    #[test]
    fn a_removal_keeps_what_was_there_before() {
        let first = b"[Shared]\r\nName=M\xfcller\r\nA = 1\r\nList=S\xfcd, own\r\n".to_vec();
        let changes = [
            change(Edit::Set, "Shared", "A", "1"),
            change(Edit::AddTag, "Shared", "List", "OWN"),
            change(Edit::Create, "Shared", "Name", "x"),
            change(Edit::AddTag, "Shared", "List", "new"),
            change(Edit::Set, "Shared", "B", "2"),
            change(Edit::Set, "Shared", "B", "2"),
            change(Edit::Remove, "Shared", "None", ""),
        ];
        let digits = effects(&changes, |path| (path == r"C:\a.ini").then(|| first.clone())).unwrap();
        assert_eq!(digits, "0001100");
        let mut text = first.clone();
        for change in &changes {
            text = change.apply(&text).unwrap();
        }
        assert_eq!(text, b"[Shared]\r\nName=M\xfcller\r\nA = 1\r\nList=S\xfcd, own,new\r\nB=2\r\n");
        for change in undo(&changes, Some(&digits)).unwrap() {
            text = change.apply(&text).unwrap();
        }
        assert_eq!(text, first);
        assert!(undo(&changes, Some("1")).is_none());
        assert!(undo(&changes, None).unwrap().is_empty());
        assert!(effects(&changes, |_| None).is_none());
    }

    #[test]
    fn the_receipt_field_is_the_last_one() {
        for (plain, whole) in [("", ";;!Ini=01"), ("Main", "Main;;!Ini=01"), ("A;B;Dir=x", "A;B;Dir=x;!Ini=01")] {
            let mut text = String::from(plain);
            mark(&mut text, "01");
            assert_eq!(text, whole);
            let (rest, digits) = split(&text);
            assert_eq!((rest, digits, split(plain)), (plain, Some("01"), (plain, None)));
        }
    }

    #[test]
    fn rows_of_active_components_in_order() {
        let table = |file: &'static str, key: &'static str, action: &'static str, value: &'static str| {
            database(&[
                ("RemoveIniFile", &[&["old"], &["b.ini"], &["Dir"], &["S"], &["K"], &["t"], &["#4"], &["Main"]]),
                (
                    "IniFile",
                    &[
                        &["one", "two"],
                        &[file, "b.ini"],
                        &["Dir", ""],
                        &["S", "S"],
                        &[key, "K"],
                        &[value, "t"],
                        &[action, "#3"],
                        &["Main", "Off"],
                    ],
                ),
            ])
        };
        let run = |db: &Streams| {
            let pool = super::super::strings(db)?;
            let part = |active| (String::from("Demo"), "exe", active, 0);
            let paths = [("Main", part(true)), ("Off", part(false))].into_iter().collect();
            let names = BTreeMap::from([("Dir", String::from("C:\\Demo\\")), ("P", String::from("text"))]);
            plan(db, &pool, &paths, &names, &BTreeMap::new(), &BTreeMap::new())
        };
        let found = run(&table("A~1.INI|a b.ini", "K", "#0", "[P]!")).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].edit, found[0].path.as_str()), (Edit::RemoveTag, r"C:\Demo\b.ini"));
        assert_eq!((found[1].path.as_str(), found[1].value.as_str()), (r"C:\Demo\a b.ini", "text!"));
        assert!(run(&table("a.ini", "K", "#2", "v")).is_none());
        assert!(run(&table(r"..\a.ini", "K", "#0", "v")).is_none());
        assert!(run(&table("a.ini", "K=", "#0", "v")).is_none());
        assert!(run(&table("a.ini", "K", "#3", "a,b")).is_none());
        assert!(run(&table("a.ini", "K", "#0", "[Unknown]")).is_none());
    }
}
