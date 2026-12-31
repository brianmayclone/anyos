//! What went wrong before this start: damaged settings that confd replaced, or
//! an update that could not replace the kernel.
use alloc::string::String;
use anyos_std::{fs, i18n::t, println, sys};

/// confd leaves here what it used instead. Its next start removes the file.
const NOTICE: &str = "/System/sysdb/restored";

/// Bundle with the symbol, title and text
pub type Notice = (&'static str, &'static str, String);

pub fn restored() -> Option<Notice> {
    let used = fs::read_to_string(NOTICE).ok()?;
    let text = if used == "copy" {
        t("anyOS uses a copy from an earlier start.")
    } else {
        t("anyOS uses the default settings.")
    };
    Some(("/Applications/Settings.app", "The settings were damaged", String::from(text)))
}

/// For a system that is newer than its kernel
pub fn old_kernel() -> Option<Notice> {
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
    Some(("/Applications/Software Update.app", "The last update is incomplete", String::from(t("Start once from the anyOS USB stick and choose “Upgrade anyOS”."))))
}
