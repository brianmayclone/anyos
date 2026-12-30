//! The question whether one command may run as root. Everything on it comes
//! from the kernel. What the command is for follows from the command itself,
//! never from the program that asks.
use super::{commands, purpose::purpose, px, visible_text::{visible, wrap}, width};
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
    /// It does not run as root, but with the account of Windows installations.
    pub windows: bool,
}

impl Command {
    pub(super) fn new(request: &anyos_std::authorization::Command, scale: u32) -> Self {
        if request.windows() {
            return Self::windows(request, scale);
        }
        // sudo is only the way, not what runs.
        let direct = format!("{} {}", request.program, rest(&request.args));
        let line = if request.program == "/System/bin/sudo" { rest(&request.args) } else { direct.as_str() };
        let (app, mut purpose, verb) = purpose(line);
        if let Some((name, place)) = request.asker.split_once('\n') {
            // Who asks matters more than what the box below shows anyway.
            let place = if place.is_empty() { String::new() } else { format!(" ({})", commands::shown_place(place)) };
            purpose = commands::shortened(&format!("{} {}{place}", tr("Asked by", "Gefragt von"), visible(name)), 15, 310, scale);
        }
        let mut text = devices(line);
        if let Some(warning) = erased(line) {
            text.push_str(&format!("{warning}\n"));
        }
        text.push_str(&visible(line));
        if request.folder != "/" && !request.folder.is_empty() {
            text.push_str(&format!("\n{} {}", tr("Folder:", "Ordner:"), visible(&request.folder)));
        }
        let lines = wrap(&text, |line| width(13, line, scale) <= px(WIDTH, scale));
        Self { account: request.account.clone(), app, purpose, verb, lines, first: 0, windows: false }
    }

    /// A Windows program that wants to change the computer. Nobody has checked
    /// who made it, and what it says about that itself proves nothing.
    fn windows(request: &anyos_std::authorization::Command, scale: u32) -> Self {
        let name = visible(request.program.rsplit('\\').next().unwrap_or(""));
        let purpose = tr("Allow {} to change this computer?", "{} Änderungen am Computer erlauben?").replacen("{}", &name, 1);
        let mut text = format!("{}\n{}{}{}", tr("Publisher: not verified", "Herausgeber: nicht geprüft"),
            visible(&request.program), if request.args.is_empty() { "" } else { " " }, visible(&request.args));
        // Names in the arguments can count from there.
        text.push_str(&format!("\n{} {}", tr("Folder:", "Ordner:"), visible(&request.folder)));
        Self {
            account: request.account.clone(),
            app: tr("Windows Program", "Windows-Programm"),
            purpose: commands::shortened(&purpose, 15, 310, scale),
            verb: tr("Authorize", "Erlauben"),
            lines: wrap(&text, |line| width(13, line, scale) <= px(WIDTH, scale)),
            first: 0,
            windows: true,
        }
    }

    /// How a foreign program was started. None without arguments: then its name
    /// and place say all.
    pub(super) fn started(request: &anyos_std::authorization::Command, scale: u32) -> Option<Self> {
        if request.args.is_empty() {
            return None;
        }
        let text = visible(&format!("{} {}", request.program, request.args));
        let lines = wrap(&text, |line| width(13, line, scale) <= px(WIDTH, scale));
        Some(Self { account: String::new(), app: "", purpose: String::new(), verb: "", lines, first: 0, windows: false })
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

/// A line for each thing that an update installs. The names of the devices
/// come from the hardware, the command only has their places.
fn devices(line: &str) -> String {
    let mut words = line.split_ascii_whitespace();
    if words.next() != Some("/System/bin/sysupdate")
        || !matches!(words.next(), Some("install-all" | "windows-install" | "windows-driver")) {
        return String::new();
    }
    let all = anyos_std::sys::driver_targets();
    let mut text = String::new();
    for word in words {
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
        0x20_0000.. => format!("{}{}{} GiB", tenths(1 << 30) / 10, tr(".", ","), tenths(1 << 30) % 10),
        _ => format!("{} MiB", sectors / 2048),
    };
    let text = if action == "initialize" {
        tr("Everything on the disk {} ({}) is erased.", "Alles auf dem Laufwerk {} ({}) wird gelöscht.")
    } else {
        tr("Everything on {} ({}) is erased.", "Alles auf {} ({}) wird gelöscht.")
    };
    Some(text.replacen("{}", &name, 1).replacen("{}", &size, 1))
}
