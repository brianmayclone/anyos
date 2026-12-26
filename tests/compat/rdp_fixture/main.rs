//! Test only. The runner stages this outside the production sysroot and
//! changes the password only in a disposable, offline QEMU snapshot.
#![no_std]
#![no_main]

use anyos_std::{fs, ipc, process, screen_record, sys, ui, users, vec};
use libconf_schema::{manifest, RegistryScope, ServiceSchema};

#[path = "../../../system/daemons/rdpd/src/config.rs"]
mod config;
anyos_std::entry!(main);

fn password() -> bool {
    const FILE: &str = "/System/testpw";
    let mut stat = [0; 7];
    if fs::lstat(FILE, &mut stat) != 0 || stat[..4] != [0, 32, 0, 0] {
        return false;
    }
    let fd = fs::open(FILE, 0);
    if fd == u32::MAX {
        return false;
    }
    let mut data = [0u8; 33];
    let n = fs::read(fd, &mut data);
    let ok = fs::close(fd) == 0
        && n == 32
        && data[..32].iter().all(u8::is_ascii_hexdigit)
        && fs::unlink(FILE) == 0
        && core::str::from_utf8(&data[..32]).is_ok_and(|pw| users::chpasswd("root", "", pw) == 0);
    for byte in &mut data {
        unsafe { core::ptr::write_volatile(byte, 0) };
    }
    ok
}

fn apply(enabled: bool, software_avc: bool) -> bool {
    let mut policy = config::Policy::default();
    if enabled {
        policy.enabled = true;
        policy.software_avc = software_avc;
        policy.users = config::local_users()
            .into_iter()
            .filter(|(uid, name)| *uid == 0 && name == "root")
            .collect();
    }
    if !config::save(&policy) || config::load() != policy {
        return false;
    }
    let pipe = ipc::pipe_open("rdpd");
    pipe != 0 && pipe != u32::MAX && ipc::pipe_write(pipe, b"reload\n") == 7
}

fn pin() -> bool {
    let spec = manifest("rdpd", RegistryScope::System, 1, &[], &[], &[]);
    let schema = ServiceSchema::new("rdptest", &spec);
    let pin = schema.read_string("fingerprint").unwrap_or_default();
    if pin.len() != 64 || !pin.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    anyos_std::println!("rdptest: fingerprint {}", pin);
    true
}

/// Let root in over VNC with the password "testonly".
fn vnc() -> bool {
    let spec = manifest("services/vncd", RegistryScope::System, 2, &[], &[], &[]);
    let schema = ServiceSchema::new("rdptest", &spec);
    schema.write_bool("config/accept_connections", true).is_ok()
        && schema.write_bool("config/allow_root", true).is_ok()
        && schema.write_string("config/allowed_users_csv", "root").is_ok()
        && schema.write_string("config/password", "testonly").is_ok()
}

fn picture() -> bool {
    let mut info = [0; 3];
    sys::capture_screen(&mut [], &mut info);
    sys::capture_screen(&mut vec![0; info[0] as usize * info[1] as usize], &mut info)
}

/// Runs in the place of Screenshot. A program that could not be replaced keeps
/// its rights, and the one that takes its place does not get them.
fn exec() -> bool {
    let missing = picture() && process::exec("/System/bin/missing", "missing") == u32::MAX;
    // The head of a program and nothing behind it
    let mut file = [0; 128];
    file[..4].copy_from_slice(b"\x7fELF");
    let broken = missing
        && fs::write_bytes("/tmp/broken", &file).is_ok()
        && picture()
        && process::exec("/tmp/broken", "broken") == u32::MAX;
    if broken && picture() {
        anyos_std::println!("rdptest: replacing");
        process::exec("/System/bin/rdptest", "rdptest nopicture");
    }
    false
}

/// A program that nobody has allowed anything gets the size of the screen and
/// no picture. After the consent of the user it does.
fn screen() -> bool {
    let mut info = [0; 3];
    let refused = !sys::capture_screen(&mut [], &mut info);
    let mut pixels = vec![0u32; info[0] as usize * info[1] as usize];
    let any = |pixels: &[u32]| pixels.iter().any(|p| p & 0xffffff != 0);
    if !refused || pixels.is_empty() || sys::capture_screen(&mut pixels, &mut info) || any(&pixels) {
        anyos_std::println!("rdptest: a picture without a consent");
        return false;
    }
    anyos_std::println!("rdptest: no picture of {}x{}", info[0], info[1]);
    if !screen_record::request() {
        return false;
    }
    for _ in 0..600 {
        match screen_record::read(&mut pixels) {
            Some(screen_record::Picture::Waiting) if any(&pixels) => return false,
            Some(screen_record::Picture::Waiting) => process::sleep(50),
            Some(screen_record::Picture::Ready { .. }) => {
                // The consent is not for the other call.
                let other = sys::capture_screen(&mut vec![0; pixels.len()], &mut info);
                screen_record::stop();
                anyos_std::println!("rdptest: allowed");
                return any(&pixels) && !other;
            }
            _ => {
                anyos_std::println!("rdptest: refused");
                return !any(&pixels);
            }
        }
    }
    false
}

const NOTE: &str = "/System/var/rdptest-record";

/// Records until the consent ends. This goes on without the Terminal, so it
/// can also outlive the session. `NOTE` tells the runner how far it is.
fn record() -> bool {
    let note = |text: &str| fs::write_bytes(NOTE, text.as_bytes()).is_ok();
    let mut info = [0; 3];
    sys::capture_screen(&mut [], &mut info);
    let mut pixels = vec![0u32; info[0] as usize * info[1] as usize];
    if pixels.is_empty() || !note("waits") || !screen_record::request() {
        return false;
    }
    let mut recording = false;
    loop {
        pixels.fill(0);
        match screen_record::read(&mut pixels) {
            Some(screen_record::Picture::Waiting) if !recording => {}
            Some(screen_record::Picture::Ready { .. }) => {
                if !recording && !note("records") {
                    return false;
                }
                recording = true;
            }
            None => break,
            _ => return note("wrong answer"),
        }
        process::sleep(20);
    }
    if !recording {
        return note("refused");
    }
    // The failed call and all later ones leave the buffer empty, also once
    // somebody has signed in again.
    for round in 0..400 {
        if pixels.iter().any(|p| *p != 0) {
            return note("a picture after the end");
        }
        if round == 0 && !note("ended") {
            return false;
        }
        process::sleep(100);
        if screen_record::read(&mut pixels).is_some() {
            return note("an answer after the end");
        }
    }
    note("stayed black")
}

fn main() -> u32 {
    if process::getuid() != 0 {
        return 1;
    }
    let ok = match process::args(&mut [0u8; 256]).trim() {
        "settings" => {
            let tid = process::launch_app("/Applications/Settings.app", "--rdp");
            tid < 0x80000000 && tid > 0
        }
        "vnc" => vnc(),
        "large" => ui::window::set_resolution(1280, 1024),
        "small" => ui::window::set_resolution(1024, 768),
        "screen" => screen(),
        "exec" => exec(),
        "record" => record(),
        "background" => {
            let tid = process::spawn("/System/bin/rdptest", "rdptest record");
            tid != u32::MAX && process::detach(tid)
        }
        "note" => {
            anyos_std::println!("rdptest: note {}", fs::read_to_string(NOTE).unwrap_or_default());
            true
        }
        "nopicture" => !picture(),
        "pin" => pin(),
        "password" => password(),
        "enable" => apply(true, false),
        "avc" => apply(true, true),
        "disable" => apply(false, false),
        _ => false,
    };
    anyos_std::println!("rdptest: {}", if ok { "OK" } else { "FAILED" });
    u32::from(!ok)
}
