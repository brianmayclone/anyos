//! What the dialog says: one sentence that everybody understands, and all that
//! the kernel knows about it for the details. What a command is for follows
//! from the command itself, never from the program that asks.
use super::{commands, page::{px, width}, purpose::purpose, visible_text::{visible, wrap}, wording::{self, quoted}};
use alloc::{format, string::{String, ToString}, vec::Vec};
use anyos_std::{authorization::{Action, Command, Prompt}, i18n::either as tr};

/// Lines of the details that are visible at once
pub(super) const LINES: usize = 5;
/// Widths at 100 %
const DETAILS: i32 = 396;
pub(super) const BESIDE_ICON: i32 = 338;

/// Size of the lines that say what is lost. A sign takes room in front of them.
pub(super) const LOSS: i32 = 15;
pub(super) const SIGN: i32 = 24;

/// A text beside the picture
fn lines(text: &str, size: i32, scale: u32) -> Vec<String> {
    let most = BESIDE_ICON - if size == LOSS { SIGN } else { 0 };
    let fits = |line: &str| width(size, line, scale) <= px(most, scale);
    wording::words(text, fits).unwrap_or_else(|| wrap(text, fits))
}

pub(super) struct Question {
    /// Only this account can agree. Empty: any administrator, by name.
    pub account: String,
    pub sentence: Vec<String>,
    /// Quiet lines below the sentence
    pub notes: Vec<String>,
    /// What is lost, as clear as the sentence and with a sign
    pub loss: Vec<String>,
    pub verb: &'static str,
    /// Above the details: with which rights it happens
    pub rights: &'static str,
    pub details: Vec<String>,
    pub first: usize,
}

impl Question {
    /// None if the kernel does not say what the question is about.
    pub(super) fn new(prompt: &Prompt, scale: u32) -> Option<Self> {
        match prompt.action {
            Action::RunAsAdmin => {
                let command = prompt.command()?;
                Some(if command.windows() { Self::windows(&command, scale) } else { Self::root(&command, scale) })
            }
            Action::Commands => Some(Self::commands(prompt.subject(), &prompt.command()?, scale)),
            _ => Some(Self::maintenance(prompt, scale)),
        }
    }

    fn build(sentence: (&str, &str), notes: &[String], details: &str, scale: u32) -> Self {
        let fits = |size: i32, most: i32| move |line: &str| width(size, line, scale) <= px(most, scale);
        Self {
            account: String::new(),
            sentence: wording::sentence(sentence.0, sentence.1, 2, fits(16, BESIDE_ICON)),
            notes: notes.iter().flat_map(|note| lines(note, 13, scale)).collect(),
            loss: Vec::new(),
            verb: tr("Authorize", "Erlauben"),
            rights: "",
            details: wrap(details, fits(13, DETAILS)),
            first: 0,
        }
    }

    fn root(request: &Command, scale: u32) -> Self {
        // sudo is only the way, not what runs.
        let direct = format!("{} {}", request.program, rest(&request.args));
        let line = if request.program == "/System/bin/sudo" { rest(&request.args) } else { direct.as_str() };
        let purpose = purpose(line);
        let mut notes = Vec::new();
        let mut loss = purpose.loss.map(String::from);
        let mut text = devices(line);
        if let Some(warning) = erased(line) {
            text.push_str(&format!("{warning}\n"));
            loss = Some(warning);
        }
        if purpose.starts_others {
            notes.push(tr("It runs further commands, see Details.", "Führt weitere Befehle aus, siehe Details.").into());
        }
        if let Some((name, place)) = request.asker.split_once('\n') {
            let asked = tr("Asked by {}", "Gefragt von {}");
            notes.extend(wording::sentence(asked, name, 1, |line| width(13, line, scale) <= px(BESIDE_ICON, scale)));
            let place = if place.is_empty() { String::new() } else { format!(" ({})", commands::shown_place(place)) };
            text.push_str(&format!("{} {}{place}\n", tr("Asked by:", "Gefragt von:"), visible(name)));
        }
        text.push_str(&visible(line));
        if request.folder != "/" && !request.folder.is_empty() {
            text.push_str(&format!("\n{} {}", tr("Folder:", "Ordner:"), visible(&request.folder)));
        }
        Self {
            account: request.account.clone(),
            verb: purpose.verb,
            loss: loss.map_or(Vec::new(), |loss| lines(&loss, LOSS, scale)),
            rights: tr("This runs as root:", "Das wird als root ausgeführt:"),
            ..Self::build((purpose.text, &purpose.name), &notes, &text, scale)
        }
    }

    /// A Windows program that wants to change the computer. Nobody has checked
    /// who made it, and what it says about that itself proves nothing.
    fn windows(request: &Command, scale: u32) -> Self {
        let unchecked = tr("Publisher not verified", "Herausgeber nicht geprüft");
        // Names in the arguments can count from the folder.
        let text = format!("{}{}{}\n{} {}", visible(&request.program), if request.args.is_empty() { "" } else { " " },
            visible(&request.args), tr("Folder:", "Ordner:"), visible(&request.folder));
        let (name, removes) = wording::windows(&request.program, &request.args);
        let sentence = if removes {
            tr("Remove a Windows program from this computer?", "Ein Windows-Programm von diesem Computer entfernen?")
        } else {
            tr("{} wants to install or change something on this computer.",
                "{} möchte etwas auf diesem Computer installieren oder ändern.")
        };
        Self {
            account: request.account.clone(),
            rights: tr("This runs with the rights of an administrator:", "Das läuft mit Administratorrechten:"),
            ..Self::build((sentence, name), &[unchecked.into()], &text, scale)
        }
    }

    /// A foreign program that wants to use `aos`
    fn commands(subject: &str, request: &Command, scale: u32) -> Self {
        let (name, place) = subject.split_once('\n').unwrap_or((subject, ""));
        let mut text = format!("{} {}", tr("Program:", "Programm:"), visible(name));
        if !place.is_empty() {
            text.push_str(&format!("\n{} {}", tr("Location:", "Ort:"), commands::shown_place(place)));
        }
        if !request.args.is_empty() {
            text.push_str(&format!("\n{} {} {}", tr("Started as:", "Gestartet mit:"), visible(&request.program), visible(&request.args)));
        }
        for line in [
            tr("The commands can also show information about this computer.", "Die Befehle können auch Auskunft über den Computer geben."),
            tr("“Once” is for one command. Otherwise it does not ask again.", "„Einmal“ gilt für einen Befehl. Sonst fragt es nicht erneut."),
        ] {
            text.push_str(&format!("\n{line}"));
        }
        let note = tr("They can use your files, but get no administrator rights.",
            "Sie können deine Dateien nutzen, bekommen aber keine Administratorrechte.");
        Self {
            rights: tr("About this program:", "Über dieses Programm:"),
            ..Self::build((tr("{} wants to run anyOS commands in your name.", "{} möchte anyOS-Befehle in deinem Namen ausführen."), name),
                &[note.into()], &text, scale)
        }
    }

    /// Work on what all users share. The names in it are plain, the kernel checks that.
    fn maintenance(prompt: &Prompt, scale: u32) -> Self {
        let visit = prompt.system_image == 30;
        let app = match prompt.system_image {
            1 => tr("Linux Manager", "Linux-Verwaltung"),
            2 => "App Store",
            3 => "Terminal",
            4 => "Linux",
            5 => "Windows",
            13 => tr("Own Drivers", "Eigene Treiber"),
            14 => tr("Settings", "Einstellungen"),
            15 => tr("macOS Apps", "macOS-Programme"),
            16 => "anyOS Studio",
            30 => tr("Remote Driver Assistance", "Treiber-Fernhilfe"),
            33 => "Finder",
            20 => tr("App Installer", "App-Installation"),
            _ => "",
        };
        let who = if app.is_empty() { String::from(tr("An unknown program", "Ein unbekanntes Programm")) } else { quoted(app) };
        // LXE sends "local deb" for a file, without a package name.
        // For APT it sends the action, the names and a count of any remaining packages.
        let linux = matches!(prompt.action, Action::LinuxPackages | Action::LinuxSetup);
        let local = linux && prompt.subject() == "local deb";
        let (deed, names) = if local {
            ("local", "")
        } else if linux { prompt.subject().split_once(' ').unwrap_or_default() } else { ("", prompt.subject()) };
        let count: usize = names.split_ascii_whitespace().filter(|_| linux).map(|n| n.strip_prefix('+').and_then(|n| n.parse().ok()).unwrap_or(1)).sum();
        let (install, remove, repair) = (tr("Install", "Installieren"), tr("Remove", "Entfernen"), tr("Repair", "Reparieren"));
        let allow = tr("Authorize", "Erlauben");
        let one = count == 1;
        let (wish, verb, note) = match prompt.action {
            Action::LinuxRuntime => (tr("wants to set up Linux programs on this computer.", "möchte Linux-Programme auf diesem Computer einrichten."), install, ""),
            Action::LinuxSetup if local => (tr("wants to set up Linux and install a program from a file.", "möchte Linux einrichten und ein Programm aus einer Datei installieren."), install, ""),
            Action::LinuxPackages if local => (tr("wants to install a Linux program from a file.", "möchte ein Linux-Programm aus einer Datei installieren."), install, ""),
            Action::LinuxSetup if deed == "install" && count > 1 => (
                tr("wants to set up Linux and install # packages with their dependencies.",
                   "möchte Linux einrichten und # Pakete installieren – mit allem, was sie brauchen."), install, "",
            ),
            Action::LinuxSetup if one => (tr("wants to set up Linux and install {}.", "möchte Linux einrichten und {} installieren."), install, ""),
            Action::LinuxSetup => (tr("wants to set up Linux and install a program.", "möchte Linux einrichten und ein Programm installieren."), install, ""),
            Action::LinuxPackages => match (deed, one) {
                ("install", true) => (tr("wants to install {} for Linux.", "möchte {} für Linux installieren."), install, ""),
                ("install", _) => (tr("wants to install # Linux packages with their dependencies.", "möchte # Linux-Pakete installieren – mit allem, was sie brauchen."), install, ""),
                ("remove", true) => (tr("wants to remove {} from Linux.", "möchte {} aus Linux entfernen."), remove, ""),
                ("remove", _) => (tr("wants to remove # Linux packages.", "möchte # Linux-Pakete entfernen."), remove, ""),
                _ => (tr("wants to change the Linux programs of all users.", "möchte Linux-Programme für alle Benutzer ändern."), allow, ""),
            },
            Action::LinuxRepair => (tr("wants to repair the Linux environment.", "möchte die Linux-Umgebung reparieren."), repair, ""),
            Action::LinuxRemoval => (tr("wants to remove the Linux environment.", "möchte die Linux-Umgebung entfernen."), remove,
                tr("Linux programs and their shared data are deleted.", "Linux-Programme und ihre gemeinsamen Daten werden gelöscht.")),
            Action::WindowsRuntime => (tr("wants to set up or update the Windows environment.", "möchte die Windows-Umgebung einrichten oder aktualisieren."), allow, ""),
            Action::WindowsRepair => (tr("wants to repair the Windows environment.", "möchte die Windows-Umgebung reparieren."), repair, ""),
            Action::InstallDriver => {
                let full = tr("It gets full access to this computer.", "Er erhält vollen Zugriff auf den Computer.");
                match (visit, one) {
                    (true, true) => (tr("wants to keep the driver {}.", "möchte den Treiber {} behalten."), tr("Keep", "Behalten"), full),
                    (true, _) => (tr("wants to keep drivers after the visit.", "möchte Treiber nach dem Besuch behalten."), tr("Keep", "Behalten"),
                        tr("They get full access to this computer.", "Sie erhalten vollen Zugriff auf den Computer.")),
                    _ => (tr("wants to install the driver {}.", "möchte den Treiber {} installieren."), install, full),
                }
            }
            Action::RemoveDriver => (tr("wants to remove the driver {}.", "möchte den Treiber {} entfernen."), remove,
                tr("It no longer starts with this computer.", "Er startet nicht mehr mit dem Computer.")),
            Action::DriverVisit => (tr("wants to show your devices to a developer.", "möchte deine Geräte einem Entwickler zeigen."), allow,
                tr("The computer restarts.", "Der Computer startet neu.")),
            Action::Applications => (tr("wants to change the programs of all users.", "möchte Programme für alle Benutzer ändern."), allow, ""),
            Action::RunAsAdmin | Action::Commands => ("", allow, ""),
        };
        // The kernel lets the program change this place only.
        let place = if prompt.action == Action::Applications { prompt.subject() } else { "" };
        let folder = place.strip_suffix('/');
        let (wish, names) = match (folder, place.rsplit_once('/')) {
            (Some(folder), _) => (tr("wants to change what all users have in {}.", "möchte den Inhalt von {} für alle Benutzer ändern."), folder),
            (None, Some((_, name))) if anyos_std::fs::lstat(place, &mut [0; 7]) == 0 =>
                (tr("wants to change {} for all users.", "möchte {} für alle Benutzer ändern."), name),
            (None, Some((_, name))) => (tr("wants to add {} for all users.", "möchte {} für alle Benutzer hinzufügen."), name),
            _ => (wish, names),
        };
        let mut text = format!("{} {}", tr("Program:", "Programm:"), if app.is_empty() { tr("unknown", "unbekannt") } else { app });
        if !place.is_empty() {
            text.push_str(&format!("\n{} {}", tr("Location:", "Ort:"), visible(place)));
        } else if !names.is_empty() {
            let label = if linux { tr("Packages:", "Pakete:") } else { tr("Driver:", "Treiber:") };
            text.push_str(&format!("\n{label} {}", visible(names)));
        }
        let scope = match prompt.action {
            Action::InstallDriver | Action::RemoveDriver | Action::DriverVisit => tr("It changes the drivers of this computer.", "Das ändert die Treiber dieses Computers."),
            _ => tr("It holds for all users of this computer.", "Das gilt für alle Benutzer dieses Computers."),
        };
        if linux && !local && !matches!(deed, "install" | "remove") && !prompt.subject().is_empty() {
            text.push_str(&format!("\n{}", visible(prompt.subject())));
        }
        text.push_str(&format!("\n{scope}"));
        let removal = prompt.action == Action::LinuxRemoval;
        let mut notes: Vec<String> = Some(note).filter(|n| !n.is_empty() && !removal).map(String::from).into_iter().collect();
        notes.extend(wording::destination(place, |line| width(13, line, scale) <= px(BESIDE_ICON, scale)));
        let whole = format!("{who} {}", wish.replacen('#', &count.to_string(), 1));
        Self {
            verb,
            loss: if removal { lines(note, LOSS, scale) } else { Vec::new() },
            rights: tr("This runs with the rights of an administrator:", "Das läuft mit Administratorrechten:"),
            ..Self::build((&whole, names), &notes, &text, scale)
        }
    }

    /// The Windows tile for its programs, otherwise the picture of who asks
    pub(super) fn picture(prompt: &Prompt) -> u32 {
        match prompt.action {
            Action::Commands => commands::environment(prompt.subject()),
            Action::RunAsAdmin if prompt.command().is_some_and(|c| c.windows()) => 5,
            _ => prompt.system_image,
        }
    }

    pub(super) fn scroll(&mut self, step: i32) {
        let last = self.details.len().saturating_sub(LINES);
        self.first = self.first.saturating_add_signed(step as isize).min(last);
    }

    /// Which lines are visible, if not all are
    pub(super) fn place(&self) -> Option<String> {
        let last = (self.first + LINES).min(self.details.len());
        (self.details.len() > LINES).then(|| format!("{}-{last} / {}", self.first + 1, self.details.len()))
    }
}

/// The arguments without the name of the program
fn rest(args: &str) -> &str {
    args.split_once(' ').map_or("", |(_, rest)| rest)
}

/// A line for each thing that an update installs. The names of the devices
/// come from the hardware, the command only has their places.
fn devices(line: &str) -> String {
    let mut words = line.split_ascii_whitespace();
    if words.next() != Some("/System/bin/sysupdate") {
        return String::new();
    }
    // Only these take several devices.
    let count = match words.next() {
        Some("install-all") => usize::MAX,
        Some("windows-install" | "windows-driver" | "driver-remove") => 1,
        // In front of the device is the kind of the package.
        Some("driver-add") if words.next().is_some() => 1,
        _ => return String::new(),
    };
    let all = anyos_std::sys::driver_targets();
    let mut text = String::new();
    for word in words.take(count) {
        let known = all.iter().find(|t| {
            let [bus, device, function] = t.place;
            format!("{bus:02x}:{device:02x}.{function}") == word
        });
        if let Some(t) = known {
            let role = if t.usb { libdevices::names::usb_role(t.class) } else { libdevices::names::role(t.class) };
            let maker = libdevices::names::maker(t.id[0]).unwrap_or("");
            text.push_str(format!("{maker} {} · {word}\n", tr(role.0, role.1)).trim_start());
        } else if !word.contains(':') {
            text.push_str(&format!("anyOS {}\n", visible(word)));
        }
    }
    text
}

/// A line with the disk, its model and size and what is lost. Model and size come
/// from `--expect`, and the disk editor stops if they are not those of the disk.
fn erased(line: &str) -> Option<String> {
    let words: Vec<&str> = line.split_ascii_whitespace().collect();
    let ["/System/sbin/fdisk", action @ ("initialize" | "format" | "delete"), name, .., "--expect", id, "--apply"] = words[..] else {
        return None;
    };
    let mut parts = id.splitn(6, '-').skip(4);
    let sectors: u64 = parts.next()?.parse().ok()?;
    let model = visible(parts.next()?).replace('_', " ");
    let name = match model.trim() {
        "" => visible(name),
        model => format!("{}, {model}", visible(name)),
    };
    let tenths = |unit: u64| (sectors as u128 * 512 * 10 / unit as u128) as u64;
    let size = match sectors {
        0x20_0000.. => format!("{}{}{}\u{a0}GiB", tenths(1 << 30) / 10, tr(".", ","), tenths(1 << 30) % 10),
        _ => format!("{}\u{a0}MiB", sectors / 2048),
    };
    let text = if action == "initialize" {
        tr("Everything on the disk {} ({}) is erased.", "Alles auf dem Laufwerk {} ({}) wird gelöscht.")
    } else {
        tr("Everything on {} ({}) is erased.", "Alles auf {} ({}) wird gelöscht.")
    };
    Some(text.replacen("{}", &name, 1).replacen("{}", &size, 1))
}
