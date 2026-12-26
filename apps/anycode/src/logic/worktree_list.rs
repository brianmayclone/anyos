//! Worktrees: further folders of a repository, each with another branch. There
//! and in submodules, `.git` is a file that names the folder of Git.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::branches::Branch;
use super::workspace::LINUX;
use crate::util::path;

pub const LIST: &str = "worktree list --porcelain";
/// Settings of anyOS Studio that no branch should contain.
const OWN_FILE: &str = ".anycode-workspace";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Worktree {
    /// Where anyOS finds it.
    pub folder: String,
    /// Empty if it is on no branch.
    pub branch: String,
    /// The first one, which holds the repository. It can't be removed.
    pub main: bool,
}

/// Reads the answer to `LIST`.
pub fn parse(output: &str) -> Vec<Worktree> {
    let mut list: Vec<Worktree> = Vec::new();
    for line in output.lines() {
        if let Some(folder) = line.strip_prefix("worktree /") {
            list.push(Worktree { folder: format!("{LINUX}/{folder}"), main: list.is_empty(), ..Default::default() });
        } else if let (Some(branch), Some(last)) = (line.strip_prefix("branch refs/heads/"), list.last_mut()) {
            last.branch = branch.into();
        }
    }
    list
}

/// The folder that the file `.git` in `root` names.
pub fn named_folder(text: &str, root: &str) -> Option<String> {
    let folder = text.trim().strip_prefix("gitdir:")?.trim();
    Some(match folder.strip_prefix('/') {
        Some(folder) => format!("{LINUX}/{folder}"),
        None => path::normalize(folder, root),
    })
}

/// A new folder beside the repository, named after the branch.
pub fn folder(main: &str, branch: &str, taken: impl Fn(&str) -> bool) -> String {
    let odd = |c: char| !c.is_alphanumeric() && !"._-".contains(c);
    let first = format!("{main}-{}", branch.replace(odd, "-"));
    let more = (2..).map(|n| format!("{first}-{n}"));
    core::iter::once(first.clone()).chain(more).find(|f| !taken(f)).unwrap_or(first)
}

/// The command for a new worktree. Without a branch that exists, it gets a new
/// one with this name.
pub fn add(folder: &str, name: &str, branch: Option<&Branch>) -> String {
    let folder = folder.strip_prefix(LINUX).unwrap_or(folder);
    match branch {
        None => format!("worktree add -b {name} {folder}"),
        Some(b) if b.remote => {
            let here = name.split_once('/').map_or(name, |n| n.1);
            format!("worktree add --track -b {here} {folder} {name}")
        }
        Some(_) => format!("worktree add {folder} {name}"),
    }
}

/// The list of ignored files with ours in it, None if it is there already.
pub fn ignored(text: &str) -> Option<String> {
    let end = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
    (!text.contains(OWN_FILE)).then(|| format!("{text}{end}{OWN_FILE}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktrees_with_their_branches() {
        let list = parse(
            "worktree /home/a\nHEAD 1\nbranch refs/heads/main\n\nworktree /home/a-x\nHEAD 2\nbranch refs/heads/fix/x\n\n\
             worktree /home/b\nHEAD 3\ndetached\n",
        );
        let found: Vec<_> = list.iter().map(|w| (w.folder.strip_prefix(LINUX).unwrap(), w.branch.as_str(), w.main)).collect();
        assert_eq!(found, [("/home/a", "main", true), ("/home/a-x", "fix/x", false), ("/home/b", "", false)]);
    }

    #[test]
    fn the_folder_of_git() {
        assert_eq!(named_folder("gitdir: /home/a/.git/worktrees/x\n", "/r").unwrap(), format!("{LINUX}/home/a/.git/worktrees/x"));
        assert_eq!(named_folder("gitdir: ../.git/modules/lib\n", "/r/a/lib").unwrap(), "/r/a/.git/modules/lib");
        assert_eq!(named_folder("", "/r"), None);
    }

    #[test]
    fn a_new_worktree() {
        assert_eq!(folder("/a", "fix/x y", |_| false), "/a-fix-x-y");
        assert_eq!(folder("/a", "x", |f| f != "/a-x-3"), "/a-x-3");
        let target = format!("{LINUX}/home/a-x");
        let branch = |remote| Branch { name: String::new(), remote, current: false, date: String::new() };
        assert_eq!(add(&target, "x", None), "worktree add -b x /home/a-x");
        assert_eq!(add(&target, "x", Some(&branch(false))), "worktree add /home/a-x x");
        assert_eq!(add(&target, "origin/f/x", Some(&branch(true))), "worktree add --track -b f/x /home/a-x origin/f/x");
        assert_eq!(ignored("a").unwrap(), "a\n.anycode-workspace\n");
        assert_eq!(ignored("/x/.anycode-workspace\n"), None);
    }
}
