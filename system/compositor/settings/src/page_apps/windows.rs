//! Asks WXE for the uninstaller of a Windows program and starts it. What it
//! removes and which rights it needs is between the uninstaller and WXE.
use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::{fs, ipc, process};
use core::cell::Cell;
use libanyui_client as ui;

const WXE: &str = "/System/bin/wxe";
/// As long as WXE itself waits for the uninstaller
const PATIENCE_MS: u32 = 10 * 60_000;
/// Seconds in which the other entries of a program disappear
const AFTER: u32 = 15;

/// The shortcut that the application of a Windows program starts
fn shortcut(bundle: &str) -> Option<String> {
    let info = fs::read_to_string(&format!("{bundle}/Info.conf")).ok()?;
    info.lines().find_map(|line| line.strip_prefix("wxe_link=")).map(String::from)
}

/// Calls `step` in the thread of the window until it returns true.
fn repeat(every_ms: u32, mut step: impl FnMut() -> bool + 'static) {
    let timer = Rc::new(Cell::new(0));
    let own = timer.clone();
    timer.set(ui::set_timer(every_ms, move || {
        if step() {
            ui::kill_timer(own.get());
        }
    }));
}

/// `done` gets what the uninstaller removes, or none if there is no uninstaller
/// that certainly belongs to this program.
pub(super) fn uninstaller(bundle: &str, done: impl FnOnce(Option<String>) + 'static) {
    let Some(link) = shortcut(bundle) else { return done(None) };
    let pipe = ipc::pipe_create(&format!("settings-uninstall-{}", process::getpid()));
    if pipe == 0 || pipe == u32::MAX {
        return done(None);
    }
    let tid = process::spawn_piped(WXE, &format!("wxe uninstall --name {link}"), pipe);
    if tid == 0 || tid >= process::STOPPED {
        ipc::pipe_close(pipe);
        return done(None);
    }
    let mut output = Vec::new();
    let mut done: Option<Box<dyn FnOnce(Option<String>)>> = Some(Box::new(done));
    repeat(50, move || {
        // Look at the end first, then read the rest of its output.
        let status = process::try_waitpid(tid);
        let mut buffer = [0u8; 512];
        loop {
            let n = ipc::pipe_read(pipe, &mut buffer) as usize;
            if n == 0 || n > buffer.len() || output.len() > 4096 {
                break;
            }
            output.extend_from_slice(&buffer[..n]);
        }
        if status == process::STILL_RUNNING || status == process::STOPPED {
            return false;
        }
        ipc::pipe_close(pipe);
        let name = core::str::from_utf8(&output).ok().and_then(|text| text.lines().last()).map(str::trim).filter(|name| status == 0 && !name.is_empty());
        if let Some(done) = done.take() {
            done(name.map(String::from));
        }
        true
    });
}

/// Opens the uninstaller. `gone` follows once the application has disappeared,
/// and some more times, because others of the program may go after it.
/// The user may take their time there, or change their mind.
pub(super) fn uninstall(bundle: &str, mut gone: impl FnMut() + 'static) {
    let Some(link) = shortcut(bundle) else { return };
    let tid = process::spawn(WXE, &format!("wxe uninstall {link}"));
    if tid == 0 || tid >= process::STOPPED {
        return;
    }
    // Closing the settings must not break off a removal.
    process::detach(tid);
    let bundle = String::from(bundle);
    let started = anyos_std::sys::uptime_ms();
    let mut left = AFTER;
    repeat(1000, move || {
        if fs::lstat(&bundle, &mut [0; 7]) != 0 {
            gone();
            left -= 1;
            return left == 0;
        }
        anyos_std::sys::uptime_ms().wrapping_sub(started) > PATIENCE_MS
    });
}
