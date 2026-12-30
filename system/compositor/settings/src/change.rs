//! Changes one setting of the computer as root. Whoever is not root is asked
//! for the password of an administrator, by the desktop and not by this window.
use alloc::{boxed::Box, format, string::String, vec::Vec};
use anyos_std::{authorization, ipc, process};
use libanyui_client as ui;

const PROGRAM: &str = "/System/bin/settingsctl";

struct Running {
    tid: u32,
    pipe: u32,
    timer: u32,
    output: Vec<u8>,
    done: Box<dyn FnOnce(Result<(), String>)>,
}
/// One question at a time. The event loop is the only thread that uses it.
static mut RUNNING: Option<Running> = None;
fn running() -> &'static mut Option<Running> {
    unsafe { &mut *core::ptr::addr_of_mut!(RUNNING) }
}

/// `done` gets a text for the user if nothing changed. It is in English, for `t`.
pub fn apply(args: &str, done: impl FnOnce(Result<(), String>) + 'static) {
    if running().is_some() {
        return done(Err("Answer the open question first.".into()));
    }
    let pipe = ipc::pipe_create(&format!("settings-change-{}", process::getpid()));
    if pipe == 0 || pipe == u32::MAX {
        return done(Err("The change could not be saved.".into()));
    }
    let (program, args) = authorization::as_admin(PROGRAM, &format!("settingsctl {args}"));
    let tid = process::spawn_piped(&program, &args, pipe);
    if tid == 0 || tid >= process::STOPPED {
        ipc::pipe_close(pipe);
        return done(Err("The change could not be saved.".into()));
    }
    // Closing the window does not take back what was agreed to.
    process::detach(tid);
    let timer = ui::set_timer_raw(100, poll, 0);
    *running() = Some(Running { tid, pipe, timer, output: Vec::new(), done: Box::new(done) });
}

extern "C" fn poll(_: u32, _: u32, _: u64) {
    let Some(r) = running() else { return };
    // Look at the end first, then read the rest of its output.
    let status = process::try_waitpid(r.tid);
    let mut buffer = [0u8; 256];
    loop {
        let n = ipc::pipe_read(r.pipe, &mut buffer) as usize;
        if n == 0 || n > buffer.len() || r.output.len() > 1024 {
            break;
        }
        r.output.extend_from_slice(&buffer[..n]);
    }
    if status == process::STILL_RUNNING || status == process::STOPPED {
        return;
    }
    let Some(r) = running().take() else { return };
    ui::kill_timer(r.timer);
    ipc::pipe_close(r.pipe);
    (r.done)(match status {
        0 => Ok(()),
        authorization::NOT_ALLOWED => Err("Nothing was changed. An administrator has to agree.".into()),
        _ => {
            let text = core::str::from_utf8(&r.output).unwrap_or("");
            let reason = text.lines().find_map(|line| line.strip_prefix("ERROR "));
            Err(reason.unwrap_or("The change could not be saved.").trim().into())
        }
    });
}
