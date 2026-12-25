//! The branches of a repository: which ones there are, and going to another.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// A name in a branch list never contains a colon or a space.
pub const LIST: &str = "for-each-ref --sort=-committerdate --format=%(HEAD):%(refname):%(committerdate:short) refs/heads refs/remotes";

#[derive(Clone, PartialEq, Debug)]
pub struct Branch {
    /// With the name of the other repository in front if it is only there.
    pub name: String,
    pub remote: bool,
    pub current: bool,
    /// Day of the last commit.
    pub date: String,
}

/// Reads the answer to `LIST`. A branch that is here and elsewhere is there
/// once.
pub fn parse(output: &str) -> Vec<Branch> {
    let mut list = Vec::new();
    for line in output.lines() {
        let mut parts = line.splitn(3, ':');
        let (Some(head), Some(name), Some(date)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let local = name.strip_prefix("refs/heads/");
        let remote = name.strip_prefix("refs/remotes/").filter(|n| !n.ends_with("/HEAD"));
        let Some(name) = local.or(remote) else { continue };
        list.push(Branch { name: name.into(), remote: local.is_none(), current: head == "*", date: date.trim().into() });
    }
    let here: Vec<String> = list.iter().filter(|b| !b.remote).map(|b| b.name.clone()).collect();
    list.retain(|b| !b.remote || !here.iter().any(|name| Some(name.as_str()) == b.name.split_once('/').map(|n| n.1)));
    list
}

/// The command that goes to this branch.
pub fn command(branch: &Branch) -> String {
    // A branch from elsewhere gets one here with the same name.
    format!("switch {}{}", if branch.remote { "--track " } else { "" }, branch.name)
}

/// A name that Git takes, made of what the user has typed.
pub fn name(typed: &str) -> Option<String> {
    let words: Vec<&str> = typed.split_whitespace().collect();
    let name = words.join("-");
    let odd = |c: char| c.is_control() || "~^:?*[\\\"'".contains(c);
    let bad = name.is_empty()
        || name == "HEAD"
        || name.starts_with(['-', '/', '.'])
        || name.ends_with(['/', '.'])
        || name.ends_with(".lock")
        || ["..", "//", "/.", "@{"].iter().any(|part| name.contains(part))
        || name.contains(odd);
    (!bad).then_some(name)
}

/// Where a branch goes that no other repository knows yet. `config` is the
/// text of the settings of the repository.
pub fn unpublished(config: &str, branch: &str) -> Option<String> {
    let sections = || config.lines().map(str::trim).filter(|l| l.starts_with('['));
    let known = format!("[branch \"{branch}\"]");
    let mut inside = false;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == known;
        } else if inside && line.starts_with("merge") {
            return None;
        }
    }
    let remotes: Vec<&str> =
        sections().filter_map(|l| l.strip_prefix("[remote \"")?.strip_suffix("\"]")).collect();
    let first = remotes.iter().find(|r| **r == "origin").or(remotes.first())?;
    (!branch.is_empty()).then(|| String::from(*first))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branches_are_listed_once() {
        let output = " :refs/heads/fix/a:2026-12-24\n*:refs/heads/main:2026-12-20\n :refs/remotes/origin/HEAD:2026-12-20\n \
                      :refs/remotes/origin/main:2026-12-20\n :refs/remotes/origin/fix/b:2026-11-01\nwarning: x\n";
        let list = parse(output);
        let names: Vec<_> = list.iter().map(|b| (b.name.as_str(), b.remote, b.current)).collect();
        assert_eq!(names, [("fix/a", false, false), ("main", false, true), ("origin/fix/b", true, false)]);
        assert_eq!(list[0].date, "2026-12-24");
        assert_eq!(command(&list[0]), "switch fix/a");
        assert_eq!(command(&list[2]), "switch --track origin/fix/b");
    }

    #[test]
    fn names_are_checked() {
        assert_eq!(name("  new  menu "), Some("new-menu".into()));
        assert_eq!(name("fix/größe"), Some("fix/größe".into()));
        for bad in ["", " ", "-x", "a..b", "a:b", "x.lock", "a/", "HEAD", "a\\b", "/a", "a/.b", "@{1"] {
            assert_eq!(name(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_new_branch_is_not_published() {
        let config = "[core]\n\tbare = false\n[remote \"other\"]\n\turl = a\n[remote \"origin\"]\n\turl = b\n\
                      [branch \"main\"]\n\tremote = origin\n\tmerge = refs/heads/main\n[branch \"half\"]\n\tremote = origin\n";
        assert_eq!(unpublished(config, "main"), None);
        assert_eq!(unpublished(config, "new"), Some("origin".into()));
        assert_eq!(unpublished(config, "half"), Some("origin".into()));
        assert_eq!(unpublished("[core]\n", "new"), None);
        assert_eq!(unpublished(config, ""), None);
    }
}
