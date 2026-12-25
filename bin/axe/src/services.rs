//! The free services that stand in for those of Google run once for all apps.
//! The launcher of an app asks for them when the app does. They are nobody's
//! child, so that they outlive the app, and end by themselves without apps.
use crate::session::{BASE, ROOTFS};
use anyos_std::{format, process};

const NAME: &str = "com.google.android.gms";

/// Packages that all apps find without installing them.
pub fn provides(package: &str) -> bool {
    package == NAME || package == "com.android.vending"
}

/// `system` describes the system as for every app: network, language, time zone.
pub fn start(system: &str) {
    let args = format!(
        "{BASE}/tree /home/axe-{}/{NAME} {BASE}/tree/product/app/gms/gms.apk - 420 800 160 +SERVICES=1 {system}",
        process::getuid()
    );
    let tid = process::lxe_spawn(&format!("{ROOTFS}{BASE}/enter"), &args);
    if tid != 0 && tid != u32::MAX {
        process::detach(tid);
    }
}
