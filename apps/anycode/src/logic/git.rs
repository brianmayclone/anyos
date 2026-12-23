use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::workspace;
use crate::util::path;

/// Status of a file tracked by git.
#[derive(Clone, Copy, PartialEq)]
pub enum FileStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

/// A single changed file entry from `git status --porcelain`.
#[derive(Clone)]
pub struct ChangedFile {
    pub status: FileStatus,
    pub staged: bool,
    pub path: String,
}

/// A compact commit entry for the source-control timeline graph.
#[derive(Clone)]
pub struct GitTimelineEntry {
    pub line: String,
}

/// Aggregated state of a git repository.
pub struct GitState {
    pub is_repo: bool,
    pub root: String,
    pub branch: String,
    pub changed_files: Vec<ChangedFile>,
    pub timeline: Vec<GitTimelineEntry>,
    /// Why the last command failed, in the words of Git.
    pub error: String,
}

impl GitState {
    pub fn empty() -> Self {
        Self {
            is_repo: false,
            root: String::new(),
            branch: String::new(),
            changed_files: Vec::new(),
            timeline: Vec::new(),
            error: String::new(),
        }
    }

    pub fn staged_count(&self) -> usize {
        self.changed_files.iter().filter(|f| f.staged).count()
    }

    pub fn unstaged_count(&self) -> usize {
        self.changed_files.iter().filter(|f| !f.staged).count()
    }
}

/// The type of git operation currently running.
#[derive(Clone, Copy, PartialEq)]
pub enum GitOp {
    Status,
    Branch,
    Timeline,
    Init,
    Add,
    Commit,
    Push,
    Pull,
}

/// A running git command with pipe output capture.
/// Mirrors the BuildProcess pattern from build.rs.
pub struct GitProcess {
    pub tid: u32,
    pub pipe_id: u32,
    pub finished: bool,
    pub output: Vec<u8>,
}

/// Git of the Linux environment. It knows more than that of anyOS, and it is
/// the one that builds use there.
const LINUX_GIT: &str = "/usr/bin/git";

fn linux_git(root: &str) -> bool {
    workspace::relative(root, workspace::LINUX).is_some_and(|dir| !dir.contains(' '))
        && path::exists(&format!("{}{LINUX_GIT}", workspace::LINUX))
}

/// Git does not know whose changes these are.
pub fn author_missing(output: &str) -> bool {
    ["Please tell me who you are", "empty ident name", "unable to auto-detect email"]
        .iter()
        .any(|text| output.contains(text))
}

fn author_section(name: &str, email: &str) -> String {
    let quoted = |text: &str| {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        text.replace('\\', "\\\\").replace('"', "\\\"")
    };
    format!("[user]\n\tname = \"{}\"\n\temail = \"{}\"\n", quoted(name), quoted(email))
}

/// Enters the author in the settings of the repository, where the Git of a
/// terminal finds them too.
pub fn set_author(root: &str, name: &str, email: &str) -> bool {
    let file = path::join(root, ".git/config");
    let Ok(mut text) = anyos_std::fs::read_to_string(&file) else { return false };
    let section = author_section(name, email);
    // Git did not accept it, so once more would not help.
    if text.contains(&section) {
        return false;
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&section);
    anyos_std::fs::write_bytes(&file, text.as_bytes()).is_ok()
}

/// Whether there is a Git for a project in this folder.
pub fn available(git_path: &str, root: &str) -> bool {
    path::exists(git_path) || linux_git(root)
}

impl GitProcess {
    /// Runs Git in a folder.
    pub fn run(git_path: &str, root: &str, args: &str) -> Option<Self> {
        if linux_git(root) {
            // The output goes to a window, not to a person at a terminal.
            let args = format!("--no-pager -c color.ui=never {args}");
            return Self::spawn("/System/bin/lxe", &workspace::linux_command(root, "git", &args)?);
        }
        anyos_std::fs::chdir(root);
        Self::spawn(git_path, args)
    }

    /// Commits what is staged.
    pub fn commit(git_path: &str, root: &str, message: &str) -> Option<Self> {
        // Arguments for Linux programs cannot contain spaces.
        const FILE: &str = ".git/ANYCODE_MESSAGE";
        if linux_git(root) && path::is_directory(&path::join(root, ".git")) {
            anyos_std::fs::write_bytes(&path::join(root, FILE), message.as_bytes()).ok()?;
            return Self::run(git_path, root, &format!("commit -q -F {FILE}"));
        }
        Self::run(git_path, root, &format!("commit -m \"{}\"", message.replace('"', "'")))
    }

    /// Spawn a git command with stdout piped.
    fn spawn(git_path: &str, args: &str) -> Option<Self> {
        if git_path.is_empty() {
            return None;
        }
        let pipe_id = anyos_std::ipc::pipe_create("anycode:git");
        if pipe_id == 0 {
            return None;
        }
        let full_args = full_argv_string(git_path, args);
        let tid = anyos_std::process::spawn_piped(git_path, &full_args, pipe_id);
        if tid == u32::MAX {
            anyos_std::ipc::pipe_close(pipe_id);
            return None;
        }
        Some(Self {
            tid,
            pipe_id,
            finished: false,
            output: Vec::new(),
        })
    }

    /// Poll for new output. Accumulates into self.output.
    pub fn poll(&mut self) {
        if self.finished {
            return;
        }
        let mut buf = [0u8; 1024];
        loop {
            let n = anyos_std::ipc::pipe_read(self.pipe_id, &mut buf);
            if n == 0 || n == u32::MAX {
                break;
            }
            self.output.extend_from_slice(&buf[..n as usize]);
        }
    }

    /// Check if the git command has finished. Returns Some(exit_code) if done.
    pub fn check_finished(&mut self) -> Option<u32> {
        if self.finished {
            return Some(0);
        }
        let status = anyos_std::process::try_waitpid(self.tid);
        if status != anyos_std::process::STILL_RUNNING && status != u32::MAX {
            self.finished = true;
            self.poll();
            anyos_std::ipc::pipe_close(self.pipe_id);
            Some(status)
        } else {
            None
        }
    }

    /// Get the collected output as a string.
    pub fn output_str(&self) -> &str {
        core::str::from_utf8(&self.output).unwrap_or("")
    }
}

fn full_argv_string(cmd: &str, args: &str) -> String {
    let argv0 = path::basename(cmd);
    if args.trim().is_empty() {
        String::from(argv0)
    } else {
        format!("{} {}", argv0, args)
    }
}

/// Find the repository root for a workspace path.
///
/// This handles regular repositories (`.git/`), worktrees/submodules where
/// `.git` can be a file, and folders opened below the repository root.
pub fn find_repository_root(start: &str) -> Option<String> {
    if start.is_empty() {
        return None;
    }

    let mut current = String::from(start);
    loop {
        let dot_git = format!("{}/.git", current);
        if path::exists(&dot_git) {
            return Some(current);
        }

        let parent = String::from(path::parent(&current));
        if parent.is_empty() || parent == current {
            break;
        }
        current = parent;
    }

    None
}

/// Check if a directory belongs to a git repository.
pub fn is_git_repo(root: &str) -> bool {
    find_repository_root(root).is_some()
}

/// Parse the output of `git status --porcelain` into a list of changed files.
pub fn parse_status_porcelain(output: &str) -> Vec<ChangedFile> {
    let mut files = Vec::new();
    for line in output.split('\n') {
        if line.len() < 4 {
            continue;
        }
        let bytes = line.as_bytes();
        // Warnings arrive on the same way.
        if bytes[2] != b' ' || !bytes[..2].iter().all(|b| b" MTADRCU?!".contains(b)) {
            continue;
        }
        let index_status = bytes[0];
        let worktree_status = bytes[1];
        let file_path = String::from(&line[3..]);

        // Staged change (index column has a non-space, non-? character)
        if index_status != b' ' && index_status != b'?' {
            files.push(ChangedFile {
                status: char_to_status(index_status),
                staged: true,
                path: file_path.clone(),
            });
        }
        // Working tree change
        if worktree_status != b' ' {
            files.push(ChangedFile {
                status: if worktree_status == b'?' {
                    FileStatus::Untracked
                } else {
                    char_to_status(worktree_status)
                },
                staged: false,
                path: file_path,
            });
        }
    }
    files
}

fn char_to_status(c: u8) -> FileStatus {
    match c {
        b'M' => FileStatus::Modified,
        b'A' => FileStatus::Added,
        b'D' => FileStatus::Deleted,
        b'R' => FileStatus::Renamed,
        b'U' => FileStatus::Conflicted,
        b'?' => FileStatus::Untracked,
        _ => FileStatus::Modified,
    }
}

/// Parse the output of `git branch --show-current`.
pub fn parse_branch(output: &str) -> String {
    let trimmed = output.trim();
    String::from(trimmed)
}

/// Parse `git log --graph --decorate --oneline` output for timeline display.
pub fn parse_timeline(output: &str) -> Vec<GitTimelineEntry> {
    let mut entries = Vec::new();
    for line in output.split('\n') {
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            continue;
        }
        entries.push(GitTimelineEntry {
            line: String::from(trimmed),
        });
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authors() {
        assert!(author_missing("fatal: unable to auto-detect email address (got 'a@b.(none)')"));
        assert!(!author_missing("nothing to commit, working tree clean"));
        assert_eq!(author_section("Ada \"A\" L\\\n", "a@b"), "[user]\n\tname = \"Ada \\\"A\\\" L\\\\\"\n\temail = \"a@b\"\n");
    }

    #[test]
    fn messages_are_not_files() {
        let files = parse_status_porcelain("fatal: failed to read index\n M a b.rs\nA  c.rs\n?? d\n");
        let found: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.staged)).collect();
        assert_eq!(found, [("a b.rs", false), ("c.rs", true), ("d", false)]);
    }
}
