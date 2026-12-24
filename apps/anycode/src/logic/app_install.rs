//! Puts the app of the open project beside the other apps of this computer.
//! Settings > Apps removes it again.
use alloc::{boxed::Box, format, string::String};
use core::{
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, Ordering},
};
use anyos_std::{
    authorization::Action,
    fs,
    i18n::{t, tf},
    process::{self, Thread},
};
use libanyui_client::{self as anyui, MessageBox, MessageBoxType};

use super::{app_project, commands};
use crate::{app, ui::confirm_dialog, util::path};

const APPS: &str = "/Applications";
/// Mode 0755 as the kernel stores it, the same as in bin/mxe/src/install.rs.
const PROGRAM: u16 = 0xF311;

/// Waiting for an administrator can take over a minute, and the permission is
/// for the thread that asked: it copies the files as well.
struct Job {
    from: String,
    name: String,
    result: Result<(), &'static str>,
}

static BUSY: AtomicBool = AtomicBool::new(false);
static JOB: AtomicPtr<Job> = AtomicPtr::new(ptr::null_mut());
static DONE: AtomicPtr<Job> = AtomicPtr::new(ptr::null_mut());
/// Only the interface touches these two.
static mut WORKER: Option<Thread> = None;
static mut TIMER: u32 = 0;

/// Asks and then builds and installs.
pub fn request() {
    if BUSY.load(Ordering::Acquire) {
        return;
    }
    let s = app();
    let project = s.current_project.as_ref();
    let Some((root, name)) = project.and_then(|p| Some((p.root.clone(), p.app.clone()?))) else {
        return notice(t("Only an app in Rust can be installed so far. Open its project, or create one with the template for apps."));
    };
    let target = place(&name);
    let old = path::exists(&target);
    if old && id(&target).is_none_or(|old| Some(old) != id(&root)) {
        let text = "Another app is already called {}. Choose another name for yours: NAME in the Makefile, name and exec in Info.conf.";
        return notice(&tf(text, &[&name.as_str()]));
    }
    let question = if old { "Replace the installed {}?" } else { "Install {}?" };
    let detail = t("After the build it is with the other apps.");
    confirm_dialog::ask(t("Install App"), &tf(question, &[&name.as_str()]), detail, t("Install"), move || {
        if commands::offer_missing_tools() {
            return;
        }
        app().install_after_build = Some((root.clone(), name.clone()));
        if !commands::build_step() {
            build_finished(false);
        }
    });
}

/// Goes on after the build that `request` started.
pub fn build_finished(good: bool) {
    let Some((root, name)) = app().install_after_build.take() else { return };
    if !good {
        return app().status.set_analysis_status(t("The build failed, so nothing was installed"));
    }
    let job = Job { from: app_project::bundle(&root, &name), name, result: Ok(()) };
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    app().status.set_analysis_status(&tf("Installing {}...", &[&job.name.as_str()]));
    JOB.store(Box::into_raw(Box::new(job)), Ordering::Release);
    let thread = Thread::spawn_with_stack(work, 256 * 1024, "anycode-install").ok();
    let started = thread.is_some();
    unsafe { *ptr::addr_of_mut!(WORKER) = thread };
    if started {
        unsafe { TIMER = anyui::set_timer(100, poll) };
    } else if let Some(job) = take(&JOB) {
        BUSY.store(false, Ordering::Release);
        finished(&Job { result: Err("The app could not be copied. The disk may be full."), ..job });
    }
}

/// The pointer always comes from a box, and whoever swaps it out owns it.
fn take(place: &AtomicPtr<Job>) -> Option<Job> {
    let job = place.swap(ptr::null_mut(), Ordering::AcqRel);
    (!job.is_null()).then(|| *unsafe { Box::from_raw(job) })
}

fn work() {
    let Some(mut job) = take(&JOB) else { return };
    job.result = Action::Applications
        .request()
        .and_then(|_approval| install(&job.from, &place(&job.name)));
    DONE.store(Box::into_raw(Box::new(job)), Ordering::Release);
}

fn poll() {
    let Some(job) = take(&DONE) else { return };
    anyui::kill_timer(unsafe { TIMER });
    BUSY.store(false, Ordering::Release);
    finished(&job);
}

fn finished(job: &Job) {
    let name = job.name.as_str();
    match job.result {
        Ok(()) => {
            app().status.set_analysis_status(&tf("{} is installed", &[&name]));
            notice(&tf("{} is installed. You find it with the other apps, and Settings removes it again.", &[&name]));
        }
        Err(reason) => {
            app().status.set_analysis_status(t("The app was not installed"));
            MessageBox::show(MessageBoxType::Warning, t(reason), Some(t("OK")));
        }
    }
}

fn notice(text: &str) {
    MessageBox::show(MessageBoxType::Info, text, Some(t("OK")));
}

fn place(name: &str) -> String {
    format!("{APPS}/{name}.app")
}

/// What tells an app from another one with the same name.
fn id(folder: &str) -> Option<String> {
    let info = fs::read_to_string(&format!("{folder}/Info.conf")).ok()?;
    let id = info.lines().find_map(|l| l.trim().strip_prefix("id="))?.trim();
    (!id.is_empty()).then(|| String::from(id))
}

/// The new app is complete before the old one goes.
fn install(from: &str, to: &str) -> Result<(), &'static str> {
    let new = format!("{APPS}/.anycode-{}", process::getpid());
    let old = format!("{new}-old");
    // Left over if anyOS Studio was ended in the middle.
    fs::remove_tree(&new);
    if fs::mkdir(&new) != 0 {
        return Err("This account may not change the apps of this computer.");
    }
    if !copy(from, &new, 0) {
        fs::remove_tree(&new);
        return Err("The app could not be copied. The disk may be full.");
    }
    let replaced = path::exists(to);
    let moved = (!replaced || fs::rename(to, &old) == 0) && {
        let done = fs::rename(&new, to) == 0;
        if !done && replaced {
            fs::rename(&old, to);
        }
        done
    };
    if !moved {
        fs::remove_tree(&new);
        return Err("The old app could not be replaced. Quit it and try again.");
    }
    if replaced {
        fs::remove_tree(&old);
    }
    Ok(())
}

/// Copies what is in a folder. Links are left out.
fn copy(from: &str, to: &str, depth: u32) -> bool {
    let Ok(entries) = fs::read_dir(from) else { return false };
    depth < 16
        && entries.into_iter().filter(|e| e.name != "." && e.name != ".." && !e.is_symlink).all(|entry| {
            let (from, to) = (format!("{from}/{}", entry.name), format!("{to}/{}", entry.name));
            if entry.file_type == 1 {
                return fs::mkdir(&to) == 0 && copy(&from, &to, depth + 1);
            }
            let Ok(data) = fs::read_to_vec(&from) else { return false };
            // A path without an ending is the program.
            fs::write_bytes(&to, &data).is_ok() && (entry.name.contains('.') || fs::chmod(&to, PROGRAM) == 0)
        })
}
