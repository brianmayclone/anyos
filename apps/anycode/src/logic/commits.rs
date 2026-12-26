//! The commits of a repository, and what differs between two of them.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::git::{ChangedFile, FileStatus};

/// Commits of all branches, the newest first. Messages may contain anything
/// but the sign between the parts.
pub const LIST: &str = "log -n 1000 --branches --remotes --tags --decorate=short --format=%H%x1f%P%x1f%ct%x1f%an%x1f%D%x1f%s HEAD --";
/// What the first commit is compared with.
const NOTHING: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Commit {
    pub id: String,
    /// The first one, empty for the first commit of all.
    pub parent: String,
    /// Whether it joins two branches.
    pub joins: bool,
    pub seconds: u64,
    pub author: String,
    /// Branches and tags that stand here.
    pub names: String,
    pub message: String,
}

impl Commit {
    pub fn short(&self) -> &str {
        short(&self.id)
    }
}

pub fn short(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

fn is_id(text: &str) -> bool {
    text.len() >= 7 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn parse(output: &str) -> Vec<Commit> {
    let one = |line: &str| {
        let mut parts = line.splitn(6, '\x1f');
        let mut next = || parts.next();
        let id = next().filter(|id| is_id(id))?;
        let parents = next()?;
        let parent = parents.split(' ').next().unwrap_or("");
        Some(Commit {
            id: id.into(),
            parent: parent.into(),
            joins: parents.contains(' '),
            seconds: next()?.parse().unwrap_or(0),
            author: next()?.into(),
            names: names(next()?),
            message: next()?.trim().into(),
        })
    };
    output.lines().filter_map(one).collect()
}

/// "HEAD -> main, tag: v1, origin/HEAD" becomes "main, v1".
fn names(text: &str) -> String {
    let all = text.split(", ").map(|n| n.trim_start_matches("HEAD -> ").trim_start_matches("tag: "));
    let all: Vec<&str> = all.filter(|n| *n != "HEAD" && !n.ends_with("/HEAD")).collect();
    all.join(", ")
}

/// The commit in a line of the graph, like "| * 1234567 (main) Message".
pub fn in_graph(line: &str) -> Option<&str> {
    line.split(' ').find(|word| !word.is_empty() && word.bytes().any(|b| b.is_ascii_alphanumeric())).filter(|w| is_id(w))
}

/// What a commit is compared with.
#[derive(Clone, Debug, PartialEq)]
pub enum With {
    /// The commit before it.
    Before,
    /// The files as they are now.
    Now,
    /// Another commit, by its id.
    Other(String),
}

/// The command that names the files that differ.
pub fn differences(commit: &Commit, with: &With) -> String {
    let before = if commit.parent.is_empty() { NOTHING } else { &commit.parent };
    let range = match with {
        With::Before => format!("{before} {}", commit.id),
        With::Now => commit.id.clone(),
        With::Other(other) => format!("{other} {}", commit.id),
    };
    format!("diff --raw --no-abbrev --find-renames -z {range} --")
}

/// Reads the answer. Contents that Git does not have are in the file itself.
pub fn parse_differences(output: &str) -> Vec<ChangedFile> {
    let mut parts = output.split('\0');
    let mut files = Vec::new();
    while let Some(part) = parts.next() {
        // Warnings may stand in front.
        let Some(at) = part.rfind(':').filter(|at| part[..*at].is_empty() || part[..*at].ends_with('\n')) else { continue };
        let about: Vec<&str> = part[at + 1..].split(' ').collect();
        let [_, _, before, after, change] = about[..] else { continue };
        let Some(mut path) = parts.next() else { break };
        let status = match change.as_bytes().first() {
            Some(b'A') => FileStatus::Added,
            Some(b'D') => FileStatus::Deleted,
            Some(b'R' | b'C') => {
                path = parts.next().unwrap_or(path);
                FileStatus::Renamed
            }
            Some(b'U') => FileStatus::Conflicted,
            _ => FileStatus::Modified,
        };
        let id = |text: &str| if text.bytes().all(|b| b == b'0') { String::new() } else { text.into() };
        files.push(ChangedFile { status, path: path.into(), before: id(before), after: id(after), staged: false });
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commits_with_their_names() {
        let output = "warning: x\n\
            aaaaaaaa1\x1fbbbbbbbb1 cccccccc1\x1f1700000000\x1fAda L\x1fHEAD -> main, tag: v1, origin/main, origin/HEAD\x1fJoin: a\x1fb\n\
            bbbbbbbb1\x1f\x1f1600000000\x1fBo\x1f\x1fFirst\n";
        let list = parse(output);
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].short(), list[0].parent.as_str(), list[0].seconds), ("aaaaaaaa", "bbbbbbbb1", 1700000000));
        assert_eq!((list[0].names.as_str(), list[0].message.as_str()), ("main, v1, origin/main", "Join: a\x1fb"));
        assert_eq!((list[1].parent.as_str(), list[1].names.as_str()), ("", ""));
        assert_eq!((list[0].joins, list[1].joins), (true, false));
        assert!(differences(&list[1], &With::Before).contains(NOTHING));
        assert!(differences(&list[0], &With::Before).contains(" bbbbbbbb1 aaaaaaaa1 "));
        assert!(differences(&list[0], &With::Now).ends_with(" aaaaaaaa1 --"));
        assert!(differences(&list[0], &With::Other("ffffffff1".into())).contains(" ffffffff1 aaaaaaaa1 "));
    }

    #[test]
    fn the_graph_names_commits() {
        assert_eq!(in_graph("| * 1234567 (main) deadbeef1"), Some("1234567"));
        assert_eq!(in_graph("|\\  "), None);
        assert_eq!(in_graph("* message"), None);
    }

    #[test]
    fn files_that_differ() {
        let output = "warning: a: b\n:100644 100644 a1 b1 M\0src/a: b.rs\0:000000 100644 000 c1 A\0new\0\
            :100644 000000 d1 000 D\0old\0:100644 100644 e1 e2 R090\0from\0to\0:100644 100644 f1 000 M\0now\0";
        let files = parse_differences(output);
        let found: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.status, f.before.as_str(), f.after.as_str())).collect();
        assert_eq!(found, [
            ("src/a: b.rs", FileStatus::Modified, "a1", "b1"),
            ("new", FileStatus::Added, "", "c1"),
            ("old", FileStatus::Deleted, "d1", ""),
            ("to", FileStatus::Renamed, "e1", "e2"),
            ("now", FileStatus::Modified, "f1", ""),
        ]);
    }
}
