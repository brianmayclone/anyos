//! Windows driver packages. `libdevices` finds, checks and stores them. The
//! work runs as root, so for other accounts this program starts itself again
//! through the question for an administrator.
use anyos_std::{authorization, format, println, process, sys, String, Vec};
use libdevices::{
    about, cards,
    display::{self, Answer},
    model::Hardware,
    sight,
    windows::{self, Candidate, Trust},
};

struct Device {
    at: [u8; 3],
    id: [u16; 2],
    hw: Hardware,
    board: libinf::Hardware,
}
/// A device by its place, `bb:dd.f`
fn device(place: &str) -> Option<Device> {
    let found = sys::driver_targets().into_iter().find(|t| {
        let [bus, slot, function] = t.place;
        format!("{bus:02x}:{slot:02x}.{function}") == place
    });
    let Some(t) = found else {
        println!("error: There is no such device: {place}");
        return None;
    };
    let hw = if t.usb {
        println!("error: This is no PCI device.");
        return None;
    } else {
        Hardware::Pci { location: t.place, id: t.id, class: t.class }
    };
    let board = libinf::Hardware {
        usb: false,
        vendor: t.id[0],
        device: t.id[1],
        subsystem: t.subsystem,
        revision: t.revision,
    };
    Some(Device { at: t.place, id: t.id, hw, board })
}

/// Run this command as root. `None` if this process has the rights already.
fn as_admin(line: &str) -> Option<bool> {
    if process::getuid() == 0 {
        return None;
    }
    let (program, args) = authorization::as_admin("/System/bin/driverctl", &format!("driverctl {line}"));
    let tid = process::spawn(&program, &args);
    if tid == u32::MAX {
        println!("error: Administrator rights are needed.");
        return Some(false);
    }
    process::exit(process::waitpid(tid))
}
fn done(result: Result<&str, String>) -> bool {
    match result {
        Ok(text) => println!("{text}"),
        Err(ref why) => println!("error: {why}"),
    }
    result.is_ok()
}

pub fn install(line: &str, place: &str, path: &str) -> bool {
    if let Some(end) = as_admin(line) {
        return end;
    }
    let Some(d) = device(place) else { return false };
    let folder = match path.rsplit_once('/') {
        Some(("", _)) | None => {
            println!("error: The package needs a folder of its own, with its full path.");
            return false;
        }
        Some((folder, _)) => folder,
    };
    let found = windows::search(folder, d.hw, &d.board).into_iter().find_map(|c| {
        match c {
            Candidate::Windows(p) if p.inf().eq_ignore_ascii_case(path) => Some(p),
            _ => None,
        }
    });
    let Some(package) = found else {
        println!("error: This package has no driver for this device that anyOS can use.");
        return false;
    };
    // Device Manager warns of others, the question for this program does not.
    if package.trust != Trust::Signed {
        println!("error: The package has no valid signature.");
        return false;
    }
    let shown = package.display();
    let stored = package.install(d.id);
    if !shown || stored.is_err() {
        return done(stored.map(|_| windows::activate(d.at)));
    }
    let live = display::activate(d.at, &d.board);
    println!("{}", display::outcome(live));
    if live == display::Live::Failed {
        sight::after_failure();
    }
    live != display::Live::Failed
}

/// Switch the stored graphics driver of a card on or off. Asks for an
/// administrator. The end is 0 once the driver runs or is off, 3 if it waits for
/// a restart, 4 if the driver did not work, 126 if nobody agreed. Otherwise nothing
/// was tried.
pub fn choose(line: &str, word: &str, place: &str) -> bool {
    let answer = match word {
        "on" => Answer::Yes,
        "off" => Answer::No,
        _ => return false,
    };
    if let Some(end) = as_admin(line) {
        return end;
    }
    let Some(d) = device(place) else { return false };
    if let Err(why) = display::answer(d.at, &d.board, answer) {
        println!("error: {why}");
        return false;
    }
    if answer == Answer::Yes {
        let live = display::activate(d.at, &d.board);
        println!("{}", display::outcome(live));
        if live == display::Live::Failed {
            sight::after_failure();
        }
        if live == display::Live::Restart {
            process::exit(3);
        }
        let id = [d.board.vendor, d.board.device];
        if live == display::Live::Failed && about::shown(d.at, id) == about::Shown::Failed {
            process::exit(4);
        }
        return live == display::Live::Active;
    }
    if answer == Answer::No {
        let stopped = sys::stop_windows_display(d.at);
        display::announce();
        if !stopped {
            // The card has no other way to show the desktop in this start.
            println!("{}", display::later());
            process::exit(3);
        }
        return true;
    }
    true
}

/// For setup programs that an administrator approved, see `driver_setup.rs` in
/// the kernel: store the graphics package of an INF for the card it fits, and
/// start the driver. The answer is the status of this process,
/// which `driver_install.c` of WXE reads.
pub fn setup(path: &str) -> ! {
    const FAILED: u32 = 1;
    const NO_DEVICE: u32 = 3;
    const UNSIGNED: u32 = 4;
    const OTHER_KIND: u32 = 5;
    // Only the kernel starts this as root. Nobody is asked here.
    if process::getuid() != 0 {
        process::exit(FAILED);
    }
    let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    if folder.is_empty() {
        process::exit(FAILED);
    }
    let mut end = NO_DEVICE;
    // Two equal cards share one package.
    let mut stored = Vec::new();
    for t in sys::driver_targets().into_iter().filter(|t| !t.usb) {
        let [bus, slot, function] = t.place;
        let Some(d) = device(&format!("{bus:02x}:{slot:02x}.{function}")) else { continue };
        if stored.contains(&d.id) {
            continue;
        }
        let found = windows::search(folder, d.hw, &d.board).into_iter().find_map(|c| match c {
            Candidate::Windows(p) if p.inf().eq_ignore_ascii_case(path) => Some(p),
            _ => None,
        });
        let Some(package) = found else { continue };
        if !package.display() {
            process::exit(OTHER_KIND);
        }
        if package.trust != Trust::Signed {
            println!("error: The package has no valid signature.");
            process::exit(UNSIGNED);
        }
        // The order for a test names the old driver.
        let result = display::cancel(d.id).and_then(|_| package.replace(d.id));
        stored.push(d.id);
        if !done(result.map(|_| "The package is stored.")) {
            process::exit(FAILED);
        }
        end = 0;
    }
    // The setup is done with its files. What becomes of the driver shows on the
    // screen, and an earlier package stays away: the setup removed it.
    windows::keep();
    if end == 0 {
        start_all(false);
    }
    process::exit(end)
}

/// At every start of anyOS: note what became of the drivers the last time, then
/// start them.
pub fn start() -> bool {
    if process::getuid() != 0 {
        println!("error: Administrator rights are needed.");
        return false;
    }
    if !cards::settle() {
        println!("driverctl: the last start could not be noted, no graphics driver starts");
        return false;
    }
    start_all(true)
}
/// Start the graphics drivers of this computer, one after the other.
fn start_all(boot: bool) -> bool {
    let cards = sys::driver_targets().into_iter().filter(|t| !t.usb && t.class[0] == 3).filter_map(|t| {
        let [bus, slot, function] = t.place;
        device(&format!("{bus:02x}:{slot:02x}.{function}")).filter(|d| display::installed(d.id))
    });
    let cards: Vec<Device> = cards.collect();
    for d in cards {
        let activate = if boot { display::activate_boot } else { display::activate };
        let live = activate(d.at, &d.board);
        println!("driverctl: graphics driver of {:04x}:{:04x}: {:?}", d.id[0], d.id[1], live);
    }
    true
}
/// Stays with a graphics driver that has started and notes whether it works.
/// `notifyd` tells the user if anyOS had to give it up.
pub fn watch(place: &str) -> bool {
    if process::getuid() != 0 {
        return false;
    }
    let Some(d) = device(place) else { return false };
    if display::watch(d.at, &d.board) {
        sight::restart_if_lost();
    }
    true
}
/// `sight::after_failure` starts this.
pub fn lost() -> bool {
    if process::getuid() != 0 {
        return false;
    }
    sight::restart_if_lost();
    true
}

pub fn remove(line: &str, place: &str) -> bool {
    if let Some(end) = as_admin(line) {
        return end;
    }
    let Some(d) = device(place) else { return false };
    if !windows::installed(d.at, &d.board) {
        println!("error: No package is installed for this device.");
        return false;
    }
    let shown = display::installed(d.id);
    let removed = windows::remove(&d.board);
    // System Update must not bring it back by itself.
    done(removed.map(|_| {
        windows::decline(d.id);
        if !shown {
            return windows::give_back(d.at);
        }
        // -95: the card does not show the desktop, and its driver still runs.
        match sys::start_windows_driver(d.at) {
            -95 => "Removed. The driver stops at the next start.",
            _ => {
                display::announce();
                display::removed()
            }
        }
    }))
}

pub fn test(line: &str, place: &str, on: bool) -> bool {
    if let Some(end) = as_admin(line) {
        return end;
    }
    let Some(d) = device(place) else { return false };
    if on {
        done(display::request(d.at, &d.board).map(|_| "The driver is tested once, at the next start."))
    } else {
        done(display::cancel(d.id).map(|_| "No test is planned."))
    }
}
