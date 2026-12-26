use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::join::Join;
use super::workspace;
use crate::util::path;

/// Status of a file tracked by git.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum FileStatus {
    #[default]
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

/// A changed file. One that is staged and changed again is there twice.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChangedFile {
    pub status: FileStatus,
    pub staged: bool,
    pub path: String,
    /// Names of the contents before and after the change, as far as Git has
    /// told them. What is not staged is in the file itself.
    pub before: String,
    pub after: String,
}

/// A compact commit entry for the source-control timeline graph.
#[derive(Clone, PartialEq)]
pub struct GitTimelineEntry {
    pub line: String,
}

/// Aggregated state of a git repository.
#[derive(Clone, PartialEq)]
pub struct GitState {
    pub is_repo: bool,
    pub root: String,
    pub branch: String,
    pub changed_files: Vec<ChangedFile>,
    pub timeline: Vec<GitTimelineEntry>,
    /// Why the last command failed, in the words of Git.
    pub error: String,
    pub waiting: Option<Join>,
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
            waiting: None,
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
    /// Stages, unstages or discards single files.
    Files,
    /// Fetches an old version for a comparison.
    Contents,
    Push,
    Pull,
    /// Lists the branches for a choice.
    Branches,
    /// The same, to merge one.
    BranchesToMerge,
    /// Merges, applies or reverts, or gives up one of them.
    Join,
    /// Goes to another branch.
    Switch,
    /// A file as it is in the last commit.
    LastText,
    /// A file as the next commit would have it.
    StagedText,
    /// Stages or unstages one place of a file.
    StageLines,
    /// Who changed which line of a file.
    Blame,
    /// One commit with its changes.
    Show,
    /// The commits of all branches.
    Commits,
    /// The files that differ between two commits.
    Differences,
    /// Other folders of the repository, to open or to remove one.
    Worktrees,
    WorktreesToRemove,
    WorktreeBranches,
    AddWorktree,
    RemoveWorktree,
    /// Loads the repositories that belong to this one.
    Submodules,
    /// The message of the last commit, to change it.
    LastCommit,
    Amend,
    /// Puts all changes away for later.
    SetAside,
    /// Lists what was set aside.
    Aside,
    BringBack,
}

/// A running git command with pipe output capture.
/// Mirrors the BuildProcess pattern from build.rs.
pub struct GitProcess {
    pub tid: u32,
    pub pipe_id: u32,
    pub finished: bool,
    pub output: Vec<u8>,
    /// 0 if the command reads nothing.
    input: u32,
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
    let Some(file) = common_folder(root).map(|git| path::join(&git, "config")) else { return false };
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

/// Whether single files can be staged and compared.
pub fn handles_files(root: &str) -> bool {
    linux_git(root) && folder(root).is_some()
}

/// What Git knows about this folder. In worktrees and submodules, `.git` is a
/// file that names the place.
pub fn folder(root: &str) -> Option<String> {
    let git = path::join(root, ".git");
    if path::is_directory(&git) {
        return Some(git);
    }
    let text = anyos_std::fs::read_to_string(&git).ok()?;
    super::worktree_list::named_folder(&text, root).filter(|f| path::is_directory(f))
}

/// What all worktrees share, like settings and branches.
pub fn common_folder(root: &str) -> Option<String> {
    let git = folder(root)?;
    Some(match anyos_std::fs::read_to_string(&path::join(&git, "commondir")) {
        Ok(common) => path::normalize(common.trim(), &git),
        Err(_) => git,
    })
}

/// Our own settings are no change of the project. Git gets to know that only
/// here, not for others.
pub fn ignore_own_file(root: &str) {
    let Some(git) = linux_git(root).then(|| common_folder(root)).flatten() else { return };
    let file = path::join(&git, "info/exclude");
    if let Some(text) = super::worktree_list::ignored(&anyos_std::fs::read_to_string(&file).unwrap_or_default()) {
        anyos_std::fs::mkdir(&path::join(&git, "info"));
        let _ = anyos_std::fs::write_bytes(&file, text.as_bytes());
    }
}

/// Writes a file for the next command and names it as Git finds it.
fn note(root: &str, name: &str, data: &[u8]) -> Option<String> {
    let file = path::join(&folder(root)?, name);
    anyos_std::fs::write_bytes(&file, data).ok()?;
    workspace::relative(&file, workspace::LINUX).filter(|f| !f.contains(' ')).map(String::from)
}

/// What has begun and waits for its commit.
pub fn waiting(root: &str) -> Option<Join> {
    let git = folder(root)?;
    Join::ALL.into_iter().find(|join| path::exists(&path::join(&git, join.file())))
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

    /// Runs a command for one file. Its name may contain spaces, which
    /// arguments for Linux programs cannot.
    pub fn for_file(git_path: &str, root: &str, command: &str, file: &str) -> Option<Self> {
        if !handles_files(root) {
            return None;
        }
        let list = note(root, "ANYCODE_FILES", format!("{file}\0").as_bytes())?;
        let args = format!("--literal-pathspecs {command} --pathspec-from-file={list} --pathspec-file-nul");
        Self::run(git_path, root, &args)
    }

    /// Changes what is staged by a patch. The files stay as they are.
    pub fn stage_patch(git_path: &str, root: &str, patch: &str) -> Option<Self> {
        if !handles_files(root) {
            return None;
        }
        let file = note(root, "ANYCODE_PATCH", patch.as_bytes())?;
        Self::run(git_path, root, &format!("apply --cached --whitespace=nowarn {file}"))
    }

    /// Commits what is staged.
    pub fn commit(git_path: &str, root: &str, message: &str) -> Option<Self> {
        if handles_files(root) {
            // Git has prepared a message for a merge.
            if message.is_empty() {
                return Self::run(git_path, root, "commit -q --no-edit");
            }
            // Arguments for Linux programs cannot contain spaces.
            let file = note(root, "ANYCODE_MESSAGE", message.as_bytes())?;
            return Self::run(git_path, root, &format!("commit -q -F {file}"));
        }
        Self::run(git_path, root, &format!("commit -m \"{}\"", message.replace('"', "'")))
    }

    /// Adds what is staged to the last commit and gives it this message.
    pub fn amend(git_path: &str, root: &str, message: &str) -> Option<Self> {
        if !handles_files(root) {
            return None;
        }
        let file = note(root, "ANYCODE_MESSAGE", message.as_bytes())?;
        Self::run(git_path, root, &format!("commit -q --amend -F {file}"))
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
            input: 0,
        })
    }

    /// Runs a command of the Linux environment that reads `data`.
    pub fn with_input(command: &str, data: &[u8]) -> Option<Self> {
        let pipe_id = anyos_std::ipc::pipe_create("anycode:git");
        let input = anyos_std::ipc::pipe_create("anycode:git:in");
        let tid = if pipe_id == 0 || input == 0 {
            u32::MAX
        } else {
            anyos_std::ipc::pipe_write(input, data);
            anyos_std::ipc::pipe_set_eof(input);
            anyos_std::process::spawn_streams("/System/bin/lxe", &format!("lxe {command}"), pipe_id, input)
        };
        if tid == u32::MAX {
            for pipe in [pipe_id, input].into_iter().filter(|p| *p != 0) {
                anyos_std::ipc::pipe_close(pipe);
            }
            return None;
        }
        Some(Self { tid, pipe_id, finished: false, output: Vec::new(), input })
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

    /// Ends the command. It leaves behind what it has written so far.
    pub fn kill(&mut self) {
        if !self.finished {
            anyos_std::process::kill(self.tid);
            self.finished = true;
            for pipe in [self.pipe_id, self.input].into_iter().filter(|p| *p != 0) {
                anyos_std::ipc::pipe_close(pipe);
            }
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
            if self.input != 0 {
                anyos_std::ipc::pipe_close(self.input);
            }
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

/// What to ask for the changed files. Git in LXE also names the contents.
pub fn status_command(root: &str) -> &'static str {
    if linux_git(root) {
        "status --porcelain=v2 -z"
    } else {
        "status --porcelain"
    }
}

/// The output as a terminal would show it: Git writes its progress over and
/// over into the same line, only the last state counts. The way Git was started
/// is of no interest.
pub fn readable(output: &str) -> String {
    let mut text = String::new();
    for line in output.lines().filter(|l| !(l.starts_with("[ERROR]") && l.contains("lxe run:"))) {
        text.push_str(line.trim_end_matches('\r').rsplit('\r').next().unwrap_or(""));
        text.push('\n');
    }
    text
}

/// Reads the answer to `status_command`.
pub fn parse_status(output: &str) -> Vec<ChangedFile> {
    if output.contains('\0') {
        parse_contents(output)
    } else {
        parse_porcelain(output)
    }
}

/// A blob, empty when there is no such file.
fn blob(id: &str) -> String {
    String::from(if id.bytes().all(|b| b == b'0') { "" } else { id })
}

fn parse_contents(output: &str) -> Vec<ChangedFile> {
    let mut files = Vec::new();
    let mut entries = output.split('\0');
    while let Some(entry) = entries.next() {
        // Warnings arrive on the same way, before the first entry.
        let known = |e: &str| ["1 ", "2 ", "u ", "? "].iter().any(|kind| e.starts_with(kind));
        let entry = if known(entry) { entry } else { entry.rsplit('\n').next().unwrap_or("") };
        if let Some(path) = entry.strip_prefix("? ") {
            files.push(ChangedFile { status: FileStatus::Untracked, path: path.into(), ..Default::default() });
            continue;
        }
        let fields = match entry.as_bytes().first() {
            Some(b'1') => 9,
            Some(b'2') => 10,
            Some(b'u') => 11,
            _ => continue,
        };
        let parts: Vec<&str> = entry.splitn(fields, ' ').collect();
        if fields == 10 {
            // The old name of a renamed file.
            entries.next();
        }
        if parts.len() < fields || parts[1].len() != 2 {
            continue;
        }
        let path = String::from(parts[fields - 1]);
        if fields == 11 {
            files.push(ChangedFile { status: FileStatus::Conflicted, before: blob(parts[8]), path, ..Default::default() });
            continue;
        }
        let (index, tree) = (parts[1].as_bytes()[0], parts[1].as_bytes()[1]);
        if index != b'.' {
            files.push(ChangedFile {
                status: char_to_status(index),
                staged: true,
                path: path.clone(),
                before: blob(parts[6]),
                after: blob(parts[7]),
            });
        }
        if tree != b'.' {
            files.push(ChangedFile { status: char_to_status(tree), before: blob(parts[7]), path, ..Default::default() });
        }
    }
    files
}

fn parse_porcelain(output: &str) -> Vec<ChangedFile> {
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
        let (index, tree) = (bytes[0], bytes[1]);
        let file = |status, staged| ChangedFile {
            status: char_to_status(status),
            staged,
            path: String::from(&line[3..]),
            ..Default::default()
        };
        if index != b' ' && index != b'?' {
            files.push(file(index, true));
        }
        if tree != b' ' {
            files.push(file(tree, false));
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
        // A new repository has no commits, which Git reports as an error.
        if trimmed.is_empty() || trimmed.starts_with("fatal: ") {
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
    fn output_is_readable() {
        assert_eq!(readable("a 1%\ra 2%\r\n[ERROR]    lxe run: 'x' exited\nerror: b\n"), "a 2%\nerror: b\n");
    }

    #[test]
    fn files_with_contents() {
        let zero = "0000";
        let output = format!(
            "warning: x\n1 .M N... 1 2 3 aa bb src/a b.rs\01 A. N... 1 2 3 {zero} cc new.rs\0\
             1 MD N... 1 2 3 dd ee two.rs\02 R. N... 1 2 3 ff ff R100 to.rs\0from.rs\0\
             u UU N... 1 2 3 4 h1 h2 h3 both.rs\0? other/\0"
        );
        let files = parse_status(&output);
        let found: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.staged, f.before.as_str(), f.after.as_str())).collect();
        assert_eq!(found, [
            ("src/a b.rs", false, "bb", ""),
            ("new.rs", true, "", "cc"),
            ("two.rs", true, "dd", "ee"),
            ("two.rs", false, "ee", ""),
            ("to.rs", true, "ff", "ff"),
            ("both.rs", false, "h2", ""),
            ("other/", false, "", ""),
        ]);
        assert!(files[5].status == FileStatus::Conflicted && files[3].status == FileStatus::Deleted);
    }

    #[test]
    fn authors() {
        assert!(author_missing("fatal: unable to auto-detect email address (got 'a@b.(none)')"));
        assert!(!author_missing("nothing to commit, working tree clean"));
        assert_eq!(author_section("Ada \"A\" L\\\n", "a@b"), "[user]\n\tname = \"Ada \\\"A\\\" L\\\\\"\n\temail = \"a@b\"\n");
    }

    #[test]
    fn messages_are_not_files() {
        let files = parse_status("fatal: failed to read index\n M a b.rs\nA  c.rs\n?? d\n");
        let found: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.staged)).collect();
        assert_eq!(found, [("a b.rs", false), ("c.rs", true), ("d", false)]);
    }

    #[test]
    fn progress_is_one_line() {
        let output = "To origin\nWriting:  50% (1/2)\rWriting: 100% (2/2), done.\nend\r\n";
        assert_eq!(readable(output), "To origin\nWriting: 100% (2/2), done.\nend\n");
    }

    #[test]
    fn a_new_repository_has_an_empty_timeline() {
        assert!(parse_timeline("fatal: your current branch does not have any commits yet\n").is_empty());
        assert_eq!(parse_timeline("* 1234567 First\n").len(), 1);
    }
}
