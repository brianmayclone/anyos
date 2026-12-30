//! The question whether one command may run as root. Everything on it comes
//! from the kernel. What the command is for follows from the command itself,
//! never from the program that asks.
use super::{commands, px, visible_text::{visible, wrap}, width};
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::either as tr;

/// Lines of the command that are visible at once
pub(super) const LINES: usize = 4;
/// Wrapped lines have this width at 100 %.
const WIDTH: i32 = 372;

pub(super) struct Command {
    /// Only this account can agree. Empty: any administrator, by name.
    pub account: String,
    pub app: &'static str,
    pub purpose: String,
    pub verb: &'static str,
    pub lines: Vec<String>,
    pub first: usize,
}

impl Command {
    pub(super) fn new(request: &anyos_std::authorization::Command, scale: u32) -> Self {
        // sudo is only the way, not what runs.
        let direct = format!("{} {}", request.program, rest(&request.args));
        let line = if request.program == "/System/bin/sudo" { rest(&request.args) } else { direct.as_str() };
        let (app, mut purpose, verb) = purpose(line);
        if let Some((name, place)) = request.asker.split_once('\n') {
            // Who asks matters more than what the box below shows anyway.
            let place = if place.is_empty() { String::new() } else { format!(" ({})", commands::shown_place(place)) };
            purpose = commands::shortened(&format!("{} {}{place}", tr("Asked by", "Gefragt von"), visible(name)), 15, 310, scale);
        }
        let mut text = visible(line);
        if request.folder != "/" && !request.folder.is_empty() {
            text.push_str(&format!("\n{} {}", tr("Folder:", "Ordner:"), visible(&request.folder)));
        }
        let lines = wrap(&text, |line| width(13, line, scale) <= px(WIDTH, scale));
        Self { account: request.account.clone(), app, purpose, verb, lines, first: 0 }
    }

    /// How a foreign program was started. None without arguments: then its name
    /// and place say all.
    pub(super) fn started(request: &anyos_std::authorization::Command, scale: u32) -> Option<Self> {
        if request.args.is_empty() {
            return None;
        }
        let text = visible(&format!("{} {}", request.program, request.args));
        let lines = wrap(&text, |line| width(13, line, scale) <= px(WIDTH, scale));
        Some(Self { account: String::new(), app: "", purpose: String::new(), verb: "", lines, first: 0 })
    }

    pub(super) fn scroll(&mut self, step: i32) {
        let last = self.lines.len().saturating_sub(LINES);
        self.first = self.first.saturating_add_signed(step as isize).min(last);
    }

    /// Which lines are visible, if not all are
    pub(super) fn place(&self) -> Option<String> {
        let last = (self.first + LINES).min(self.lines.len());
        (self.lines.len() > LINES).then(|| format!("{}-{last} / {}", self.first + 1, self.lines.len()))
    }
}

/// The arguments without the name of the program
fn rest(args: &str) -> &str {
    args.split_once(' ').map_or("", |(_, rest)| rest)
}

/// Program, purpose and button for commands of the system. Only the full path
/// counts: a program elsewhere may have any name.
fn purpose(line: &str) -> (&'static str, String, &'static str) {
    let mut words = line.split_ascii_whitespace();
    let (path, first, second) = (words.next().unwrap_or(""), words.next().unwrap_or(""), words.next().unwrap_or(""));
    let update = tr("System Update", "Systemupdate");
    let (install, allow) = (tr("Install", "Installieren"), tr("Authorize", "Erlauben"));
    let accounts = |text: &str| (tr("User Accounts", "Benutzerkonten"), String::from(text), allow);
    match (path, first) {
        ("/System/bin/sysupdate", "install") => {
            (update, tr("Install anyOS {}.", "anyOS {} installieren.").replace("{}", &visible(second)), install)
        }
        ("/System/bin/sysupdate", "windows-install" | "windows-driver" | "driver-install") => {
            (update, tr("Install a driver.", "Einen Treiber einrichten.").into(), install)
        }
        ("/System/bin/driverctl", _) => {
            (tr("Own Drivers", "Eigene Treiber"), tr("Change drivers.", "Treiber des Computers ändern.").into(), allow)
        }
        ("/System/sbin/adduser", _) => accounts(tr("Add a user account.", "Ein Benutzerkonto anlegen.")),
        ("/System/sbin/deluser", _) => accounts(tr("Remove a user account.", "Ein Benutzerkonto löschen.")),
        ("/System/bin/passwd", _) => accounts(tr("Change a password.", "Ein Passwort ändern.")),
        ("/Applications/Settings.app/Settings", "--directory") => {
            accounts(tr("Manage directory accounts.", "Domänenkonten verwalten."))
        }
        _ => (
            tr("Administrator Rights", "Administratorrechte"),
            tr("Run with full access to this computer.", "Mit vollem Zugriff ausführen.").into(),
            allow,
        ),
    }
}
