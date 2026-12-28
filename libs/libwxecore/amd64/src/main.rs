//! Writes the system DLLs for x64 into a folder. On x86-64 `wxe` generates the
//! same files when it sets up a drive, see `install_wxe_dlls` in rootfs.rs. On
//! ARM64 they are for the programs that the translator runs.
//!
//!   wxe-amd64-set PARTS OUTPUT DLL...
//!
//! PARTS is the output of the build script of libwxecore. A DLL that was linked
//! there is copied. All others consist of routes.
extern crate alloc;
#[path = "../../src/cmdroutes.rs"]
#[allow(dead_code)]
mod cmdroutes;
#[path = "../../src/wxedll.rs"]
#[allow(dead_code)]
mod wxedll;

use std::{env, fs, path::PathBuf};

const DLL_ROUTES: &str = include_str!(concat!(env!("OUT_DIR"), "/dll_routes.txt"));
const UI_ROUTES: &str = include_str!(concat!(env!("OUT_DIR"), "/ui_routes.txt"));

fn main() {
    let mut args = env::args().skip(1);
    let mut path = || PathBuf::from(args.next().expect("wxe-amd64-set PARTS OUTPUT DLL..."));
    let (parts, output) = (path(), path());
    let write = |name: &str, image: Vec<u8>| {
        fs::write(output.join(name), image).unwrap_or_else(|error| panic!("{name}: {error}"));
    };

    // The numbers only choose different addresses, in the order of rootfs.rs.
    let mut seed = 1;
    let commands = cmdroutes::build_cmd_routes();
    for name in cmdroutes::cmd_dlls() {
        let own = name.eq_ignore_ascii_case("ntdll.dll") || name.starts_with("api-ms-win-");
        let routes: &[&str] = if own { &[DLL_ROUTES, &commands] } else { &[&commands] };
        write(name, wxedll::build_profile_dll(name, routes, seed));
        seed += 1;
    }
    for name in args {
        let linked = if name == "api-ms-win-crt-locale-l1-1-0.dll" { "locale.dll" } else { &name };
        let image = fs::read(parts.join(linked))
            .unwrap_or_else(|_| wxedll::build_profile_dll(&name, &[DLL_ROUTES, UI_ROUTES], seed));
        write(&name, image);
        seed += 1;
    }
}
