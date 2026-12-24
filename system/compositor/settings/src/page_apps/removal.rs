//! Removes a program. An account without administrator rights is asked for an
//! administrator, so this waits in a thread of its own.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use anyos_std::authorization::Action;
use anyos_std::{fs, process};
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};
use libanyui_client as ui;

type Outcome = Result<(), &'static str>;

struct Job {
    bundle: String,
    outcome: Option<Outcome>,
}

/// The one removal that runs, null if none does.
static JOB: AtomicPtr<Job> = AtomicPtr::new(ptr::null_mut());

/// `done` runs in the thread of the window.
pub fn start(bundle: &str, done: impl FnOnce(Outcome) + 'static) {
    let job = Box::into_raw(Box::new(Job { bundle: String::from(bundle), outcome: None }));
    if JOB.compare_exchange(ptr::null_mut(), job, Ordering::AcqRel, Ordering::Acquire).is_err() {
        drop(unsafe { Box::from_raw(job) });
        return done(Err("Another program is being removed. Try again afterwards."));
    }
    let Ok(thread) = process::Thread::spawn_with_stack(work, 512 * 1024, "uninstall") else {
        drop(take());
        return done(Err("The program could not be removed completely."));
    };
    let mut running = Some((thread, done));
    let timer = alloc::rc::Rc::new(core::cell::Cell::new(0));
    let own = timer.clone();
    timer.set(ui::set_timer(150, move || {
        if running.as_mut().is_none_or(|(thread, _)| thread.try_join().is_none()) {
            return;
        }
        ui::kill_timer(own.get());
        if let Some((_, done)) = running.take() {
            let outcome = take().and_then(|job| job.outcome);
            done(outcome.unwrap_or(Err("The program could not be removed completely.")));
        }
    }));
}

fn take() -> Option<Box<Job>> {
    let job = JOB.swap(ptr::null_mut(), Ordering::AcqRel);
    (!job.is_null()).then(|| unsafe { Box::from_raw(job) })
}

fn work() {
    // The window does not touch the job before this thread has ended.
    if let Some(job) = unsafe { JOB.load(Ordering::Acquire).as_mut() } {
        job.outcome = Some(remove_program(&job.bundle));
    }
}

/// The package a program was installed with, from the records of apkg.
fn owning_package(records: &str, bundle: &str) -> Option<String> {
    let records = anyos_std::json::Value::parse(records).ok()?;
    let owner = records["packages"].as_object()?.iter().find(|(_, package)| {
        package["files"].as_array().is_some_and(|files| {
            files.iter().filter_map(|file| file.as_str()).any(|file| {
                file.strip_prefix(bundle).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
        })
    });
    owner.map(|(name, _)| String::from(name))
}

/// apkg removes what it installed and refuses if another package needs it.
fn remove_program(bundle: &str) -> Outcome {
    // Programs in the own home folder need no question.
    let _approval = if bundle.starts_with("/Applications/") {
        Some(Action::Applications.request()?)
    } else {
        None
    };
    let owner = || {
        let records = fs::read_to_string("/System/etc/apkg/installed.json").ok()?;
        owning_package(&records, bundle)
    };
    if let Some(name) = owner() {
        let command = format!("apkg remove {} -y", name);
        let child = process::spawn("/System/bin/apkg", &command);
        if child != u32::MAX {
            process::waitpid(child);
        }
        if owner().is_some() {
            return Err("The program was not removed. Another package may need it.");
        }
    }
    // Also the empty folders that apkg leaves behind.
    if fs::lstat(bundle, &mut [0; 7]) != 0 || fs::remove_tree(bundle) {
        Ok(())
    } else {
        Err("The program could not be removed completely.")
    }
}
