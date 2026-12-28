//! Compiles installed apps in the background, so that they start faster. An
//! app also starts without: Android itself checks whether the result fits.
use crate::running::Running;
use crate::session::{BASE, ROOTFS};
use crate::apps;
use anyos_std::{format, fs, println, process, sys, String};

/// Only checked and unpacked. Compiled completely, an app needs several times
/// its size on the disk.
const KIND: &str = "verify";
/// A large app takes seconds. Something is wrong after this time.
const LIMIT_MS: u32 = 600_000;

/// What the result depends on: the app and the parts of the system that it was
/// compiled against.
fn state(digest: &str) -> String {
    let mut text = format!("{KIND} {digest}");
    for part in ["x86_64/boot.oat", "x86_64/boot-framework.oat", "axe.jar"] {
        let mut info = [0; 7];
        fs::stat(&format!("{ROOTFS}{BASE}/tree/system/framework/{part}"), &mut info);
        text.push_str(&format!(" {}.{}", info[1], info[6]));
    }
    text
}

/// Says for which state an app was compiled last, and whether that worked.
fn note(id: &str) -> Option<String> {
    Some(format!("{}/apps/{id}.ahead", libaxe::store_dir()?))
}

/// A failure is not repeated for the same state.
fn done(id: &str, state: &str) -> bool {
    let text = note(id).and_then(|path| fs::read_to_string(&path).ok()).unwrap_or_default();
    match text.strip_prefix(state) {
        Some(" worked") => apps::is_compiled(id),
        Some(" failed") => true,
        _ => false,
    }
}

pub fn forget(id: &str) {
    if let Some(path) = note(id) {
        fs::unlink(&path);
    }
}

/// After installing an app or updating anyOS. Returns at once.
pub fn start() {
    let tid = process::spawn("/System/bin/axe", "axe compile");
    if tid != 0 && tid != u32::MAX {
        process::detach(tid);
    }
}

/// Compile every installed app that has no result for its state. If another
/// process does this already, it takes over what is new.
pub fn run() {
    let Ok(Some(only)) = Running::enter("compiler", "") else { return };
    if let Some(store) = libaxe::store_dir() {
        crate::store::desktop::complete(&store);
    }
    loop {
        for (id, record) in apps::installed() {
            let state = state(&record.digest);
            if !done(&id, &state) {
                // Checks the package again: only what was installed is compiled.
                let worked = apps::verified(&id).is_ok_and(|app| app.digest == record.digest && compile(&id, app.parts));
                println!("AXE_COMPILED {} {}", id, worked);
                // Removed in the meantime.
                if apps::find(&id).is_none() {
                    apps::drop_compiled(&id);
                } else if let Some(path) = note(&id) {
                    let _ = fs::write_bytes(&path, format!("{state} {}", if worked { "worked" } else { "failed" }).as_bytes());
                }
            }
        }
        if only.requests().is_empty() {
            return;
        }
    }
}

fn compile(id: &str, parts: usize) -> bool {
    let args = format!("{BASE}/tree /home/axe-{}/{id} installed:{parts} - 420 800 160 +COMPILE={KIND}", process::getuid());
    let tid = process::lxe_spawn(&format!("{ROOTFS}{BASE}/enter"), &args);
    if tid == 0 || tid == u32::MAX {
        return false;
    }
    let start = sys::uptime_ms();
    loop {
        let status = process::try_waitpid(tid);
        if status != process::STILL_RUNNING {
            return status == 0;
        }
        if sys::uptime_ms().wrapping_sub(start) > LIMIT_MS {
            process::kill(tid);
        }
        process::sleep(200);
    }
}
