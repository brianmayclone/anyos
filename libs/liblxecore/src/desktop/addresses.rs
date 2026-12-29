//! Linux programs that open addresses: browsers, and programs that a browser
//! calls after a sign-in, such as `claude://`.
use super::*;
use libopen::address;

const REFUSED: u32 = 1;

/// The line for `Info.conf`, or nothing.
pub(super) fn line(app: &Entry) -> String {
    if app.schemes.is_empty() || app.terminal {
        return String::new();
    }
    let kinds: Vec<String> = app.schemes.iter().map(|scheme| address::kind(scheme)).collect();
    format!("opens={}\n", kinds.join(" "))
}

pub(super) fn announce(bundle: &str, app: &Entry) {
    if !line(app).is_empty() {
        libopen::registry::refresh(bundle);
    }
}

/// Applications of older versions know no addresses, and their starter drops
/// them. Renewed once, since it reads every installed entry.
pub(super) fn add_to_older(config: &LxeConfig) {
    let done = format!("{}/desktop-addresses", config.db);
    if path_exists_no_follow(&done) {
        return;
    }
    let mut present = Vec::new();
    existing(APPLICATIONS, 0, &mut present);
    let mut complete = true;
    for (id, bundle) in present {
        let Some(app) = lookup(config, &id).filter(|app| !line(app).is_empty()) else { continue };
        let info = format!("{bundle}/Info.conf");
        let Ok(mut text) = fs::read_to_string(&info) else { continue };
        if text.lines().any(|line| line.starts_with("opens=")) {
            continue;
        }
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&line(&app));
        let (starter, new) = (format!("{bundle}/Launch"), format!("{bundle}/.Launch-new"));
        let ready = copy_file(LAUNCHER, &new) && fs::rename(&new, &starter) == 0;
        if ready && write_bytes_atomic(&info, text.as_bytes()) {
            announce(&bundle, &app);
        } else {
            let _ = fs::unlink(&new);
            complete = false;
        }
    }
    if complete {
        write_bytes_atomic(&done, b"1\n");
    }
}

/// Starts the program of an entry with an address and returns its status. A
/// program that runs already gets the address on its own display and session
/// bus: browsers look there for their first copy and refuse to start a second.
pub(crate) fn open(config: &mut LxeConfig, app: &Entry, given: &str) -> u32 {
    let known = address::scheme(given).is_some_and(|scheme| app.schemes.contains(&scheme));
    let Some(url) = address::clean(given).filter(|_| known && !app.terminal) else {
        println!("lxe: this program does not open such an address");
        return REFUSED;
    };
    for first in running::copies(config, &app.argv[0]) {
        let display = format!("DISPLAY={}", first.display);
        let bus = format!("DBUS_SESSION_BUS_ADDRESS={}", first.bus);
        let mut command = alloc::vec!["--user", "/usr/bin/env", &*display, &*bus];
        command.extend(app.argv.iter().map(String::as_str));
        command.push(&url);
        if crate::cli::run(config, &command) == Some(0) {
            first.show();
            return 0;
        }
        // Its display is gone.
        first.forget();
    }
    let mut command = alloc::vec!["--user"];
    command.extend(app.argv.iter().map(String::as_str));
    command.push(&url);
    u32::from(!crate::cli::gui(config, &command))
}

/// Which program has which display and session bus. For each display lxegui
/// writes a file in the private folder of the user. The session of the program
/// writes the address of its bus, see bin/lxe/linux/tray/session.c.
pub mod running {
    use super::*;
    use anyos_std::{fs::Read, ipc, sys, user_dirs};

    /// Characters in the address of a session bus
    const LONGEST_BUS: usize = 200;

    pub(super) struct Copy {
        file: String,
        /// The older copy is the one that takes addresses.
        since: u32,
        server: u32,
        pub display: String,
        pub bus: String,
    }

    fn folder_and_prefix(program: &str) -> Option<(String, String)> {
        let name = program.rsplit('/').next().filter(|name| entry::leaf(name) && *name != "env")?;
        Some((user_dirs::private_temp()?, format!("lxe-display-{name}@")))
    }

    fn number(display: &str) -> Option<u32> {
        display.rsplit(':').next()?.parse().ok()
    }

    fn files(config: &LxeConfig, program: &str, display: &str) -> Option<[String; 2]> {
        let ((folder, prefix), number) = (folder_and_prefix(program)?, number(display)?);
        Some([format!("{folder}/{prefix}{number}"), bus_file(config, number)])
    }

    fn bus_file(config: &LxeConfig, number: u32) -> String {
        format!("{}/home/lxe-{}/.runtime/bus-{number}", config.rootfs, process::getuid())
    }

    pub fn announce(config: &LxeConfig, program: &str, display: &str) {
        let Some([file, bus]) = files(config, program, display) else { return };
        // An older session can have had this number.
        let _ = fs::unlink(&bus);
        let text = format!("{} {} {display}", sys::uptime_ms(), process::getpid());
        let _ = fs::write_bytes(&file, text.as_bytes());
    }

    pub fn forget(config: &LxeConfig, program: &str, display: &str) {
        for file in files(config, program, display).into_iter().flatten() {
            let _ = fs::unlink(&file);
        }
    }

    pub(super) fn copies(config: &LxeConfig, program: &str) -> Vec<Copy> {
        let Some((folder, prefix)) = folder_and_prefix(program) else { return Vec::new() };
        let items = fs::read_dir(&folder).into_iter().flatten();
        let mut found: Vec<Copy> = items
            .filter(|item| item.name.starts_with(&prefix))
            .filter_map(|item| copy(config, format!("{folder}/{}", item.name)))
            .collect();
        found.sort_by_key(|copy| copy.since);
        found
    }

    /// The program itself can write this file, so its size is not to be trusted.
    fn start_of(path: &str) -> Option<String> {
        let mut bytes = [0u8; LONGEST_BUS + 1];
        let len = fs::File::open(path).ok()?.read(&mut bytes).ok()?;
        core::str::from_utf8(&bytes[..len]).ok().map(String::from)
    }

    fn copy(config: &LxeConfig, file: String) -> Option<Copy> {
        let text = fs::read_to_string(&file).ok()?;
        let mut words = text.split(' ');
        let (since, server) = (words.next()?.parse().ok()?, words.next()?.parse().ok()?);
        let display = String::from(words.next()?);
        let bus = start_of(&bus_file(config, number(&display)?))?;
        // It becomes one argument.
        let good = |b: u8| b.is_ascii_alphanumeric() || b"-_./,=:%".contains(&b);
        (bus.len() <= LONGEST_BUS && bus.starts_with("unix:") && bus.bytes().all(good)).then_some(Copy { file, since, server, display, bus })
    }

    impl Copy {
        /// Brings the windows of the program to the front.
        pub fn show(&self) {
            const CMD_FOCUS_BY_TID: u32 = 0x100A;
            ipc::evt_chan_emit(ipc::evt_chan_create("compositor"), &[CMD_FOCUS_BY_TID, self.server, 0, 0, 0]);
        }

        pub fn forget(&self) {
            let _ = fs::unlink(&self.file);
        }
    }
}
