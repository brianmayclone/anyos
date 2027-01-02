//! Installs drivers that were built on this computer, and loads and unloads
//! them in a virtual machine for driver development.
#![no_std]
#![no_main]

use anyos_std::{authorization::Action, driver_visit, format, fs, println, process, sys, String, Vec};

mod packages;

anyos_std::entry!(main);

const STORE: &str = "/System/Drivers/modules";
const USAGE: &str = "driverctl - Install and load drivers under development

Usage: driverctl install FILE.mod   Use it from the next start of this computer
       driverctl remove NAME        No longer start it
       driverctl retry NAME         Load a driver of a visit again that was switched off
       driverctl wifi-test BUS SLOT FUNCTION   Test once on the next boot (decimal)
       driverctl wifi-cancel BUS SLOT FUNCTION Cancel a pending test
       driverctl wifi-always on|off|status BUS SLOT FUNCTION   Use it at every start, while it is connected
       driverctl i915-status        Show the one-boot selection and request number
       driverctl i915-test BUS SLOT FUNCTION   Test the supplied i915 module once
       driverctl i915-cancel BUS SLOT FUNCTION NUMBER   Cancel that request (decimal)
       driverctl i915-always on|off|status     Use it at every start, once a test shows the desktop
       driverctl package-install BB:DD.F FILE.inf   Store the Windows driver package of a device
       driverctl package-remove BB:DD.F   Remove that package
       driverctl graphics-use on|off BB:DD.F   Use the stored graphics driver of a card
       driverctl package-try BB:DD.F      Test a stored graphics package once, at the next start
       driverctl package-cancel BB:DD.F   Call that test off
       driverctl list               Show the installed drivers
       driverctl log NAME           Show what a driver printed

If the computer crashes with a new driver, the next start leaves it out.
The entry \"Without added drivers\" in the start menu starts without them.
The same is true for drivers that stayed after a visit of Remote Driver Assistance.

Only in a virtual machine for driver development:

       driverctl load FILE.mod      Load it now, or replace the loaded one
       driverctl unload NAME
       driverctl status NAME";

fn main() {
    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
    let line = process::args(&mut buf).trim();
    let args: Vec<&str> = line.split_ascii_whitespace().collect();
    // The path of a project may have blanks.
    let file = line.split_once(' ').map_or("", |(_, rest)| rest.trim().trim_matches('"'));
    let done = match args[..] {
        ["install", _, ..] => install(file),
        ["remove", name] => remove(name),
        ["retry", name] => retry(name),
        ["list"] => list(),
        ["package-install", place, _, ..] => {
            let path = file.trim_start_matches('"')[place.len()..].trim();
            packages::install(line, place, path.trim_matches('"'))
        }
        ["graphics-start"] => packages::start(),
        ["graphics-use", word, place] => packages::choose(line, word, place),
        ["graphics-watch", place] => packages::watch(place),
        ["graphics-lost"] => packages::lost(),
        ["package-setup", ..] => packages::setup(file),
        ["package-remove", place] => packages::remove(line, place),
        ["package-try", place] => packages::test(line, place, true),
        ["package-cancel", place] => packages::test(line, place, false),
        ["i915-status"] => graphics_status(),
        ["i915-test", bus, slot, function] => graphics_change(bus, slot, function, None),
        ["i915-cancel", bus, slot, function, number] => {
            let Ok(number) = number.parse() else { process::exit(1) };
            graphics_change(bus, slot, function, Some(number))
        }
        ["i915-always", word] => graphics_always(word),
        [verb @ ("wifi-test" | "wifi-cancel"), bus, slot, function] => {
            let (Ok(bus), Ok(slot), Ok(function)) = (bus.parse(), slot.parse(), function.parse()) else {
                process::exit(1)
            };
            let enable = verb == "wifi-test";
            match anyos_std::wifi_trial::change([bus, slot, function], enable) {
                Ok(()) => true,
                Err(-16) => {
                    println!("error: Another adapter already has a Wi-Fi test scheduled. Cancel that test first.");
                    false
                }
                Err(-5) => {
                    println!("error: Could not verify the Wi-Fi driver choice on disk. Check it before restarting.");
                    false
                }
                Err(code) => fail("Could not change the Wi-Fi driver choice.", code),
            }
        }
        ["wifi-always", word @ ("on" | "off" | "status"), bus, slot, function] => {
            let (Ok(bus), Ok(slot), Ok(function)) = (bus.parse(), slot.parse(), function.parse()) else {
                process::exit(1)
            };
            wifi_always([bus, slot, function], word)
        }
        // The same for programs.
        ["states"] => sys::own_drivers().map(|list| anyos_std::print!("{}", list)).is_ok(),
        ["log", name] => {
            for line in sys::own_driver_log(name).lines() {
                let (ms, text) = line.split_once('\t').unwrap_or(("0", line));
                let ms = ms.parse::<u32>().unwrap_or(0);
                println!("{:>6}.{:03}  {}", ms / 1000, ms % 1000, text);
            }
            true
        }
        ["load", file] => load(file),
        ["unload", name] => unload(name),
        ["status", name] => {
            let [state, detail] = status(name);
            println!("{}: {}{}", name, state, after(&detail));
            true
        }
        _ => {
            println!("{}", USAGE);
            args.is_empty() || args == ["--help"]
        }
    };
    process::exit(!done as u32);
}

fn after(detail: &str) -> String {
    if detail.is_empty() { String::new() } else { format!(", {detail}") }
}
fn status(name: &str) -> [String; 2] {
    sys::driver_module_status(name).unwrap_or([String::from("not loaded"), String::new()])
}
fn fail(what: &str, code: i32) -> bool {
    let why = match code {
        -2 => "It is not there.",
        -13 | -1 => "Administrator rights are needed.",
        -16 => "Programs still use it, or it cannot be removed. Restarting the virtual machine helps.",
        -17 => "A driver with this name is loaded.",
        -38 => "This system does not allow it. Use a virtual machine for driver development.",
        -95 => "It has no anyos_module_exit.",
        _ => "",
    };
    println!("error: {} {}", what, if why.is_empty() { format!("Error {code}.") } else { why.into() });
    false
}

/// Name and content of a driver file.
fn open(file: &str) -> Option<(&str, Vec<u8>)> {
    let base = file.rsplit('/').next().unwrap_or(file);
    let Some(name) = base.strip_suffix(".mod") else {
        println!("error: A driver file ends with .mod.");
        return None;
    };
    let Ok(data) = fs::read_to_vec(file) else {
        println!("error: {} cannot be read. Build the driver first.", file);
        return None;
    };
    Some((name, data))
}

fn install(file: &str) -> bool {
    let Some((name, data)) = open(file) else { return false };
    let Some(_approval) = approval(Action::InstallDriver, name) else { return false };
    if let Err((code, why)) = sys::install_own_driver(name, &data) {
        if why.is_empty() {
            return fail("The driver was not installed.", code);
        }
        println!("error: The driver was not installed. {}.", why);
        return false;
    }
    println!("{} is installed. It starts with the next start of this computer.", name);
    if sys::own_drivers().is_ok_and(|list| list.lines().any(|l| l.split('\t').next() == Some(name) && l.ends_with("\tawake"))) {
        println!("It has no support for sleep, so this computer cannot sleep while it runs.");
    }
    true
}

/// An administrator confirms every change with the password.
fn approval(action: Action, name: &str) -> Option<anyos_std::authorization::Approval> {
    match action.request_for(name) {
        Ok(approval) => Some(approval),
        Err(_) => {
            println!("error: Nothing was changed. An administrator has to allow it.");
            None
        }
    }
}

fn remove(name: &str) -> bool {
    let Some(_approval) = approval(Action::RemoveDriver, name) else { return false };
    if stayed(name) {
        let done = driver_visit::forget(name);
        println!("{}", if done { "It is removed. If it runs, it stops with the next start of this computer." } else { "error: The driver was not removed." });
        return done;
    }
    match sys::remove_own_driver(name) {
        0 => {
            println!("{} is removed. If it runs, it stops with the next start of this computer.", name);
            true
        }
        code => fail("The driver was not removed.", code),
    }
}

/// Whether it is one of a visit.
fn stayed(name: &str) -> bool {
    driver_visit::stayed().lines().any(|l| l.split('\t').next() == Some(name))
}
fn retry(name: &str) -> bool {
    if !stayed(name) {
        println!("error: No driver of a visit has this name.");
        return false;
    }
    let Some(_approval) = approval(Action::InstallDriver, name) else { return false };
    let done = driver_visit::retry(name);
    println!("{}", if done { "It loads with the next start of this computer." } else { "error: This driver is not switched off." });
    done
}

fn list() -> bool {
    for line in driver_visit::stayed().lines() {
        let mut parts = line.split('\t');
        let mut next = || parts.next().unwrap_or("");
        let (name, device, state, why) = (next(), next(), next(), next());
        println!("{} (from a visit, for {}): {}{}", name, device, state, after(why));
    }
    let list = match sys::own_drivers() {
        Ok(list) => list,
        Err(code) => return fail("The drivers cannot be listed.", code),
    };
    if list.is_empty() && driver_visit::stayed().is_empty() {
        println!("No drivers are installed.");
    }
    for line in list.lines() {
        let mut parts = line.split('\t');
        let (name, state, why) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let runs = matches!(state, "running" | "starting" | "waiting");
        let state = if state == "waiting" { "starts with the next start" } else { state };
        let sleep = if runs && parts.next() == Some("awake") { ", this computer cannot sleep while it runs" } else { "" };
        println!("{}: {}{}{}", name, state, after(why), sleep);
    }
    true
}

fn load(file: &str) -> bool {
    let Some((name, data)) = open(file) else { return false };
    let loaded = matches!(status(name)[0].as_str(), "running" | "failed");
    if loaded && !unload(name) {
        return false;
    }
    fs::mkdir(STORE);
    if fs::write_bytes(&format!("{STORE}/{name}.mod"), &data).is_err() {
        println!("error: The driver could not be copied to {}. Administrator rights are needed.", STORE);
        return false;
    }
    let start = sys::uptime_ms();
    match sys::load_driver_module(name) {
        0 => {}
        -22 => {
            println!("error: {} was rejected{}", name, after(&status(name)[1]));
            return false;
        }
        code => return fail("The driver was not loaded.", code),
    }
    let [state, detail] = settle(name, "starting");
    // What its threads print right after the start belongs to it.
    process::sleep(300);
    output(name, start);
    println!("{}: {}{}", name, state, after(&detail));
    state == "running"
}

fn unload(name: &str) -> bool {
    let start = sys::uptime_ms();
    match sys::unload_driver_module(name) {
        0 => {}
        code => return fail("The driver was not unloaded.", code),
    }
    let [state, detail] = settle(name, "stopping");
    output(name, start);
    println!("{}: {}{}", name, state, after(&detail));
    state == "unloaded"
}

fn settle(name: &str, passing: &str) -> [String; 2] {
    for _ in 0..500 {
        let now = status(name);
        if now[0] != passing {
            return now;
        }
        process::sleep(20);
    }
    status(name)
}

/// The kernel log keeps "[milliseconds] [module NAME] text".
fn output(name: &str, start: u32) {
    let mut buf = Vec::new();
    buf.resize(32 * 1024, 0u8);
    let n = sys::dmesg(&mut buf) as usize;
    let text = String::from_utf8_lossy(&buf[..n.min(buf.len())]);
    let tag = format!("[module {name}] ");
    for line in text.lines() {
        let Some((time, rest)) = line.strip_prefix('[').and_then(|l| l.split_once("] ")) else { continue };
        let recent = time.trim().parse::<u32>().is_ok_and(|t| t >= start);
        if let Some(text) = rest.strip_prefix(tag.as_str()).filter(|_| recent) {
            println!("{}", text);
        }
    }
}

fn graphics_status() -> bool {
    use anyos_std::graphics_trial::{status, State};
    match status() {
        Ok(None) => println!("i915 unavailable"),
        Ok(Some(([b, s, f], state))) => match state {
            State::Available => println!("i915 available {b} {s} {f}"),
            State::Pending(number) => println!("i915 pending {b} {s} {f} {number}"),
            State::Selected => println!("i915 selected {b} {s} {f}"),
        },
        Err(code) => return fail("Cannot verify the i915 test request.", code),
    }
    true
}

fn graphics_always(word: &str) -> bool {
    use anyos_std::graphics_trial::{always, set_always, Always};
    let on = match word {
        "on" => true,
        "off" => false,
        "status" => {
            println!("{}", match always() {
                Ok(None) => "off",
                Ok(Some(Always::On)) => "on",
                Ok(Some(Always::Trying)) => "on, this start is not confirmed yet",
                Ok(Some(Always::Failed)) => "off, the last start with it did not get as far as a sign-in",
                Ok(Some(Always::Changed)) => "off, the card or the driver has changed since",
                Err(code) => return fail("Cannot read the setting.", code),
            });
            return true;
        }
        _ => {
            println!("{USAGE}");
            return false;
        }
    };
    match set_always(on) {
        Ok(()) => true,
        Err(-16 | -19) if on => {
            println!("error: The i915 driver does not show the desktop now. Test it first with driverctl i915-test.");
            false
        }
        Err(code) => fail("Could not change the setting.", code),
    }
}

fn wifi_always(at: [u8; 3], word: &str) -> bool {
    use anyos_std::wifi_trial::{always, set_always, Always};
    if word == "status" {
        println!("{}", match always(at) {
            None => "off",
            Some(Always::On) => "on",
            Some(Always::Trying) => "on, this start is not confirmed yet",
            Some(Always::Failed) => "off, the driver did not work at a start",
        });
        return true;
    }
    match set_always(at, word == "on") {
        Ok(()) => true,
        Err(-16) => {
            println!("error: The built-in Wi-Fi driver is not connected now. Test it first and connect to a network.");
            false
        }
        Err(code) => fail("Could not change the setting.", code),
    }
}

fn graphics_change(bus: &str, slot: &str, function: &str, cancel: Option<u64>) -> bool {
    let (Ok(b), Ok(s), Ok(f)) = (bus.parse(), slot.parse::<u8>(), function.parse::<u8>()) else {
        return false;
    };
    if s >= 32 || f != 0 { return false; }
    match anyos_std::graphics_trial::change([b, s, f], cancel) {
        Ok(()) => true,
        Err(-16) => {
            println!("error: Conflicting or outdated request. Check driverctl i915-status.");
            false
        }
        Err(-5) => {
            println!("error: Could not verify the request on disk. Check before restarting.");
            false
        }
        Err(code) => fail("Could not change the i915 test request.", code),
    }
}
