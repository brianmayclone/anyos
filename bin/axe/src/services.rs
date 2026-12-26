//! The free services that stand in for those of Google run once for all apps.
//! The launcher of an app asks for them when the app does. They are nobody's
//! child, so that they outlive the app, and end by themselves without apps.
use crate::session::{BASE, ROOTFS};
use anyos_std::net::LxeStream;
use anyos_std::{format, process, String};

const NAME: &str = "com.google.android.gms";

/// Packages that all apps find without installing them.
pub fn provides(package: &str) -> bool {
    package == NAME || package == "com.android.vending"
}

/// A launcher asks for something: to start the services, or for a window where
/// they show something, such as the choice of an account. That window is a
/// program of its own, so the app that needed it does not see what is typed.
pub fn answer(launcher: &LxeStream, system: &str) {
    let mut what = [0];
    for _ in 0..100 {
        match launcher.read(&mut what) {
            1 if what[0] == b'W' => {
                let tid = process::spawn("/System/bin/axe", "axe services");
                if tid != 0 && tid != u32::MAX {
                    process::detach(tid);
                }
                return;
            }
            1 => return start(system),
            -11 => process::sleep(2),
            _ => return,
        }
    }
}

/// The window. It ends when the services have nothing more to show.
pub fn show() -> Result<(), String> {
    crate::session::run(NAME, "microG", "-", None, None)
}

/// `system` describes the system as for every app: network, language, time zone.
fn start(system: &str) {
    let args = format!(
        "{BASE}/tree /home/axe-{}/{NAME} {BASE}/tree/product/app/gms/gms.apk - 420 800 160 +SERVICES=1 {system}",
        process::getuid()
    );
    let tid = process::lxe_spawn(&format!("{ROOTFS}{BASE}/enter"), &args);
    if tid != 0 && tid != u32::MAX {
        process::detach(tid);
    }
}
