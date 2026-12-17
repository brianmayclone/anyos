//! Test only. The runner stages this outside the production sysroot and
//! changes the password only in a disposable, offline QEMU snapshot.
#![no_std]
#![no_main]

use anyos_std::{fs, ipc, process, users};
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

fn main() -> u32 {
    if process::getuid() != 0 {
        return 1;
    }
    let ok = match process::args(&mut [0u8; 256]).trim() {
        "settings" => {
            let tid = process::launch_app("/Applications/Settings.app", "--rdp");
            tid < 0x80000000 && tid > 0
        }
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
