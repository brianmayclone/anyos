//! What went wrong before this start: damaged settings that confd replaced, or
//! an update that could not replace the kernel.
use alloc::string::String;
use anyos_std::{fs, i18n::t, println, sys};

/// confd leaves here what it used instead. Its next start removes the file.
const NOTICE: &str = "/System/sysdb/restored";

/// Title and text of the message
pub fn restored() -> Option<(&'static str, String)> {
    let used = fs::read_to_string(NOTICE).ok()?;
    let text = if used == "copy" {
        t("anyOS uses a copy from an earlier start.")
    } else {
        t("anyOS uses the default settings.")
    };
    Some(("The settings were damaged", String::from(text)))
}

/// Title and text for a system that is newer than its kernel
pub fn old_kernel() -> Option<(&'static str, String)> {
    let system = option_env!("ANYOS_VERSION")?;
    let mut buf = [0; 32];
    let length = sys::sysinfo(26, &mut buf);
    let kernel = match length {
        u32::MAX => None,
        n => Some(core::str::from_utf8(buf.get(..n as usize)?).ok()?),
    };
    if !libupdate::manifest::kernel_is_older(kernel, system) {
        return None;
    }
    println!("notifyd: the kernel {} is older than the system {}", kernel.unwrap_or("without a version"), system);
    Some(("The update is incomplete", String::from(t("The kernel is older than the system. Update with an anyOS USB stick."))))
}
