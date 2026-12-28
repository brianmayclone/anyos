use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("tools/agit-hosttests should live below repo root")
        .to_path_buf()
}

fn build_agit() -> PathBuf {
    let root = repo_root();
    let output = Command::new("cargo")
        .arg("build")
        .arg("--manifest-path")
        .arg(root.join("bin/agit/Cargo.toml"))
        .arg("--no-default-features")
        .arg("--features")
        .arg("host")
        .current_dir(&root)
        .output()
        .expect("failed to spawn cargo build for agit");

    assert_success("cargo build agit(host)", &output);
    root.join("target/debug/git")
}

fn temp_repo(name: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time before UNIX_EPOCH")
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "agit-hosttest-{}-{}-{}",
        name,
        std::process::id(),
        unique
    ));
    fs::create_dir_all(&path).expect("failed to create temp repo");
    path
}

fn run(bin: &Path, cwd: &Path, args: &[&str]) -> Output {
    Command::new(bin)
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap_or_else(|err| panic!("failed to run {:?} {:?}: {}", bin, args, err))
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).replace("\r\n", "\n")
}

fn assert_success(label: &str, output: &Output) {
    assert!(
        output.status.success(),
        "{} failed with status {:?}\nstdout:\n{}\nstderr:\n{}",
        label,
        output.status.code(),
        stdout(output),
        stderr(output)
    );
}

fn assert_clean_status(output: &Output) {
    assert_success("status --porcelain", output);
    assert_eq!("", stdout(output), "stderr:\n{}", stderr(output));
}

#[test]
fn porcelain_status_tracks_untracked_staged_and_modified_files() {
    let bin = build_agit();
    let repo = temp_repo("status");

    assert_success("init", &run(&bin, &repo, &["init", "."]));

    let branch = run(&bin, &repo, &["branch", "--show-current"]);
    assert_success("branch --show-current", &branch);
    assert_eq!("main\n", stdout(&branch));

    fs::write(repo.join("hello.txt"), b"hello\n").expect("failed to write hello.txt");

    let status = run(&bin, &repo, &["status", "--porcelain"]);
    assert_success("status --porcelain", &status);
    assert_eq!("?? hello.txt\n", stdout(&status));

    let argv0_compat_status = run(&bin, &repo, &["git", "status", "--porcelain"]);
    assert_success(
        "git status --porcelain argv0 compatibility",
        &argv0_compat_status,
    );
    assert_eq!("?? hello.txt\n", stdout(&argv0_compat_status));

    assert_success("add", &run(&bin, &repo, &["add", "hello.txt"]));

    let status = run(&bin, &repo, &["status", "--porcelain"]);
    assert_success("status --porcelain after add", &status);
    assert_eq!("A  hello.txt\n", stdout(&status));

    assert_success(
        "config user.name",
        &run(&bin, &repo, &["config", "user.name", "Agit Test"]),
    );
    assert_success(
        "config user.email",
        &run(
            &bin,
            &repo,
            &["config", "user.email", "agit@example.invalid"],
        ),
    );
    assert_success("commit", &run(&bin, &repo, &["commit", "-m", "initial"]));
    assert_clean_status(&run(&bin, &repo, &["status", "--porcelain"]));

    fs::write(repo.join("hello.txt"), b"hello again\n").expect("failed to modify hello.txt");
    let status = run(&bin, &repo, &["status", "--porcelain"]);
    assert_success("status --porcelain after modify", &status);
    assert_eq!(" M hello.txt\n", stdout(&status));
}

/// The git of the host makes what agit would get from a foreign server.
fn host_git(repo: &Path, args: &[&str], input: &[u8]) -> String {
    use std::io::Write;
    let mut child = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid"])
        .args(args)
        .current_dir(repo)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("failed to spawn the git of the host");
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_success("git of the host", &output);
    stdout(&output).trim().to_string()
}

#[test]
fn checkout_refuses_names_that_leave_the_folder() {
    let bin = build_agit();
    let top = temp_repo("names");
    let repo = top.join("repo");
    fs::create_dir(&repo).unwrap();
    host_git(&repo, &["init", "-q", "-b", "main", "."], b"");
    let blob = host_git(&repo, &["hash-object", "-w", "--stdin"], b"new");
    let raw = |id: &str| -> Vec<u8> { (0..40).step_by(2).map(|at| u8::from_str_radix(&id[at..at + 2], 16).unwrap()).collect() };
    let tree = |entries: &[(&str, &str, &str)]| {
        let mut data = Vec::new();
        for (mode, name, id) in entries {
            data.extend(format!("{mode} {name}\0").bytes());
            data.extend(raw(id));
        }
        host_git(&repo, &["hash-object", "-t", "tree", "-w", "--literally", "--stdin"], &data)
    };
    let branch = |name: &str, id: &str| {
        let commit = host_git(&repo, &["commit-tree", id, "-m", name], b"");
        host_git(&repo, &["update-ref", &format!("refs/heads/{name}"), &commit], b"");
    };
    let file = tree(&[("100644", "x", &blob)]);
    branch("good", &tree(&[("100644", ".gitignore", &blob), ("40000", "a..b", &file)]));
    let names = ["..", ".git", ".GIT", ".git.", "../x", "a\\..\\..\\x", ""];
    for (i, name) in names.iter().enumerate() {
        branch(&format!("folder{i}"), &tree(&[("100644", "first", &blob), ("40000", name, &file)]));
        let deep = tree(&[("100644", name, &blob)]);
        branch(&format!("deep{i}"), &tree(&[("100644", "first", &blob), ("40000", "d", &deep)]));
    }

    let said = stdout(&run(&bin, &repo, &["checkout", "good"]));
    assert!(said.contains("Switched"), "{said}");
    assert_eq!(fs::read(repo.join("a..b/x")).unwrap(), b"new");
    for (i, name) in names.iter().enumerate() {
        for kind in ["folder", "deep"] {
            let done = run(&bin, &repo, &["checkout", &format!("{kind}{i}")]);
            assert_eq!(done.status.code(), Some(1), "{kind} {name}: scripts must notice it");
            let said = stdout(&done);
            assert!(said.contains("invalid path"), "{kind} {name}: {said}");
            assert!(!repo.join("first").exists(), "{kind} {name}: nothing may be written");
            assert!(repo.join("a..b/x").exists(), "{kind} {name}: the old files stay");
        }
    }
    let long = "n".repeat(120);
    let deep = tree(&[("40000", &long, &tree(&[("100644", &long, &blob)]))]);
    branch("long", &tree(&[("100644", "first", &blob), ("40000", &long, &deep)]));
    let said = stdout(&run(&bin, &repo, &["checkout", "long"]));
    assert!(said.contains("path too long"), "{said}");
    assert!(!repo.join("first").exists());

    // Links that somebody put into the working folder
    let beside = top.join("beside");
    fs::create_dir(&beside).unwrap();
    fs::write(beside.join("x"), "old").unwrap();
    std::os::unix::fs::symlink(&beside, repo.join("way")).unwrap();
    std::os::unix::fs::symlink(beside.join("x"), repo.join("file")).unwrap();
    branch("through", &tree(&[("40000", "way", &file)]));
    let said = stdout(&run(&bin, &repo, &["checkout", "through"]));
    assert!(said.contains("a link is in the way"), "{said}");
    branch("replace", &tree(&[("100644", "file", &blob)]));
    let said = stdout(&run(&bin, &repo, &["checkout", "replace"]));
    assert!(said.contains("(1 files)"), "{said}");
    assert_eq!(fs::read(repo.join("file")).unwrap(), b"new");
    assert_eq!(fs::read(beside.join("x")).unwrap(), b"old");
    fs::remove_dir_all(&beside).unwrap();

    assert!(!repo.join(".git/x").exists());
    assert_eq!(fs::read_dir(&top).unwrap().count(), 1, "nothing beside the repository");
    fs::remove_dir_all(&top).unwrap();
}
