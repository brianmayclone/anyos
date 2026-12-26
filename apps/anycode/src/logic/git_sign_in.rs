//! Commands that talk to other repositories. When a server wants to know who
//! is there, the user is asked and the command runs again.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};

use super::git::{GitOp, GitProcess};
use super::{extensions, git, git_server, workspace};
use crate::{app, run_git, start_git, when_git_is_free};

const SCRIPT: &str = "git-sign-in.sh";
/// One command may connect several times, for submodules once for each.
const CONNECTIONS: usize = 40;

#[derive(Clone)]
pub struct Login {
    pub server: String,
    pub name: String,
    pub password: String,
}

impl Login {
    /// Runs Git in a folder. Only this server gets the password.
    pub fn run(&self, root: &str, command: &str) -> Option<GitProcess> {
        let script = extensions::script(SCRIPT)?;
        let command = workspace::linux_command(root, "env", &format!("sh {script} {} {command}", self.server))?;
        let input = format!("{}\n{}\n", self.name, self.password).repeat(CONNECTIONS);
        GitProcess::with_input(&command, input.as_bytes())
    }
}

struct Attempt {
    op: GitOp,
    command: String,
    root: String,
    login: Option<Login>,
    /// The user wants to keep it if it is right.
    keep: bool,
}

/// What is known until anyOS Studio ends.
#[derive(Default)]
pub struct SignIns {
    logins: Vec<Login>,
    /// Which server a repository belongs to.
    servers: Vec<(String, String)>,
    attempt: Option<Attempt>,
    /// Starts as soon as Git is free.
    next: Option<Attempt>,
}

fn state() -> &'static mut SignIns {
    &mut app().git_sign_ins
}

/// Names in the keyring have no colons.
fn secret(server: &str) -> String {
    format!("git/{}", server.replace("://", "/").replace(':', "/"))
}

/// What the keyring has for a server.
fn kept(server: &str) -> Option<Login> {
    let data = libkeyring::Keyring::connect().and_then(|mut keyring| keyring.load(&secret(server))).ok()?;
    let text = String::from_utf8(data).ok()?;
    let (name, password) = text.split_once('\n')?;
    Some(Login { server: String::from(server), name: name.into(), password: password.into() })
}

fn keep(login: &Login) {
    let data = format!("{}\n{}", login.name, login.password);
    let stored = libkeyring::Keyring::connect().and_then(|mut keyring| keyring.store(&secret(&login.server), data.as_bytes()));
    if stored.is_err() {
        app().status.set_analysis_status(t("The keyring is not available."));
    }
}

/// Runs a command that needs another repository.
pub fn run(op: GitOp, command: &str) -> bool {
    let root = app().git_state.root.clone();
    let state = state();
    let login = state.servers.iter().find(|s| s.0 == root)
        .and_then(|s| state.logins.iter().find(|l| l.server == s.1)).cloned();
    begin(Attempt { op, command: command.into(), root, login, keep: false })
}

fn begin(attempt: Attempt) -> bool {
    if app().git_process.is_some() || app().git_state.root != attempt.root {
        return false;
    }
    let started = match &attempt.login {
        None => run_git(attempt.op, &attempt.command),
        Some(login) => {
            let process = login.run(&attempt.root, &attempt.command);
            process.is_some() && start_git(attempt.op, process)
        }
    };
    if started {
        state().attempt = Some(attempt);
    }
    started
}

/// A command has ended. True if it goes on after a sign-in, so that its
/// failure is no news yet.
pub fn ended(op: GitOp, output: &str, failed: bool) -> bool {
    let Some(attempt) = state().attempt.take().filter(|a| a.op == op) else { return false };
    let refusal = git_server::refused(output).filter(|_| failed && git::handles_files(&attempt.root));
    let Some(refusal) = refusal else {
        if let Some(login) = attempt.login.filter(|_| !failed) {
            accepted(&attempt.root, login, attempt.keep);
        }
        return false;
    };
    let tried = attempt.login.clone().filter(|l| l.server == refusal.server);
    let name = match next(&refusal, tried.as_ref()) {
        Ok(login) => return begin(Attempt { login: Some(login), keep: false, ..attempt }),
        Err(name) => name,
    };
    let server = refusal.server;
    let status = if tried.is_some() { "{} did not accept the sign-in" } else { "{} wants a sign-in" };
    app().status.set_analysis_status(&tf(status, &[&git_server::host(&server)]));
    let (command, root) = (attempt.command, attempt.root);
    let wanted = server.clone();
    crate::ui::sign_in_dialog::show(&app().main_window(), git_server::host(&wanted), git_server::is_open(&wanted), &name, tried.is_some(), move |name, password, keep| {
        app().status.set_analysis_status("");
        let login = Login { server: server.clone(), name: name.into(), password: password.into() };
        self::state().next = Some(Attempt { op, command: command.clone(), root: root.clone(), login: Some(login), keep });
        when_git_is_free(resume);
    });
    true
}

/// What to try after a refusal: another login that is known, or the name to
/// begin with when the user is asked.
pub fn next(refusal: &git_server::Refusal, tried: Option<&Login>) -> Result<Login, String> {
    let server = &refusal.server;
    let state = state();
    let known = state.logins.iter().find(|l| l.server == *server).cloned();
    state.logins.retain(|l| l.server != *server);
    let kept = kept(server);
    match (tried, known.or(kept)) {
        (None, Some(login)) => Ok(login),
        (Some(login), _) => Err(login.name.clone()),
        (None, None) => Err(refusal.name.clone()),
    }
}

/// The server has accepted a login.
pub fn accepted(root: &str, login: Login, keep: bool) {
    if keep {
        self::keep(&login);
    }
    remember(root, login);
}

fn resume() {
    // Another project may be open by now, then nothing happens.
    if let Some(attempt) = state().next.take() {
        begin(attempt);
    }
}

fn remember(root: &str, login: Login) {
    let state = state();
    state.servers.retain(|s| s.0 != root);
    state.servers.push((root.into(), login.server.clone()));
    state.logins.retain(|l| l.server != login.server);
    state.logins.push(login);
}
