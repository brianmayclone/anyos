//! Copying and moving in the background, with a window that shows how far it is.
use super::transfers::{self, going_on, BYTES, CHECKING, STOP};
use super::{app, i18n, refresh_current, ui, Widget};
use anyos_std::{authorization::{Action, Refused}, fs, process::Thread, Box, String, Vec};
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering};

/// Small copies are done before a window would be of use.
const WINDOW_AFTER_MS: u32 = 500;

struct Job {
    sources: Vec<String>,
    folder: String,
    moving: bool,
}

/// Belongs to the thread of the window.
pub struct Operation {
    sources: Vec<String>,
    folder: String,
    moving: bool,
    thread: Option<Thread>,
    timer: u32,
    started: u32,
    window: Option<Shown>,
    /// Finder closes as soon as the unfinished copy is gone.
    leaving: bool,
}

struct Shown {
    window: ui::Window,
    name: ui::Label,
    amount: ui::Label,
    bar: ui::ProgressBar,
}

static JOB: AtomicPtr<Job> = AtomicPtr::new(core::ptr::null_mut());
static FINISHED: AtomicBool = AtomicBool::new(false);
/// The password prompt is open.
static ASKING: AtomicBool = AtomicBool::new(false);
/// Why nothing was changed: 0 it was, 1 refused, 2 no answer in time, 3 other questions are open
static DECLINED: AtomicU32 = AtomicU32::new(0);
static CURRENT: AtomicU32 = AtomicU32::new(0);
static SUCCEEDED: AtomicU32 = AtomicU32::new(0);
static TOTAL: AtomicU64 = AtomicU64::new(0);

fn work() {
    let job = JOB.swap(core::ptr::null_mut(), Ordering::Acquire);
    if !job.is_null() {
        let job = unsafe { Box::from_raw(job) };
        // Something new for all users. `refused` in Finder explains why the apps
        // that are there stay. The approval belongs to this thread, holds only
        // for the place in the question and ends with the copy.
        let approval = transfers::needs_approval(&job.folder).then(|| {
            ASKING.store(true, Ordering::Relaxed);
            let only = match &job.sources[..] {
                [path] => path.rsplit('/').next().and_then(|name| transfers::available(&job.folder, name)),
                _ => None,
            };
            let answer = Action::Applications.ask(&transfers::place_to_ask(&job.folder, only));
            ASKING.store(false, Ordering::Relaxed);
            answer
        });
        if let Some(Err(why)) = &approval {
            let why = match why {
                Refused::Expired => 2,
                Refused::Busy => 3,
                _ => 1,
            };
            DECLINED.store(why, Ordering::Relaxed);
            FINISHED.store(true, Ordering::Release);
            return;
        }
        TOTAL.store(job.sources.iter().map(|path| size(path, 0)).sum(), Ordering::Relaxed);
        for (i, path) in job.sources.iter().enumerate() {
            if going_on().is_none() {
                break;
            }
            CURRENT.store(i as u32, Ordering::Relaxed);
            let ok = if job.moving {
                transfers::move_to(path, &job.folder)
            } else {
                transfers::copy_to(path, &job.folder).is_some()
            };
            SUCCEEDED.fetch_add(ok as u32, Ordering::Relaxed);
        }
    }
    FINISHED.store(true, Ordering::Release);
}

fn size(path: &str, depth: u32) -> u64 {
    let mut stat = [0; 7];
    if depth >= 48 || going_on().is_none() || fs::lstat(path, &mut stat) != 0 || stat[2] & 1 != 0 {
        return 0;
    }
    if stat[0] != 1 {
        return fs::full_size(path, stat[1]);
    }
    let Ok(entries) = fs::read_dir(path) else { return 0 };
    entries
        .filter(|entry| entry.name != "." && entry.name != ".." && !entry.is_symlink)
        .map(|entry| match entry.is_dir() {
            true => size(&anyos_std::format!("{path}/{}", entry.name), depth + 1),
            false => entry.size,
        })
        .sum()
}

pub fn start(sources: Vec<String>, folder: String, moving: bool) {
    if sources.is_empty() || app().copying.is_some() {
        return;
    }
    for flag in [&STOP, &FINISHED, &CHECKING, &ASKING] {
        flag.store(false, Ordering::Relaxed);
    }
    for count in [&CURRENT, &SUCCEEDED, &DECLINED] {
        count.store(0, Ordering::Relaxed);
    }
    for count in [&BYTES, &TOTAL] {
        count.store(0, Ordering::Relaxed);
    }
    let job = Box::new(Job { sources: sources.clone(), folder: folder.clone(), moving });
    JOB.store(Box::into_raw(job), Ordering::Release);
    let Ok(thread) = Thread::spawn_with_stack(work, 512 * 1024, "Finder copy") else {
        drop(unsafe { Box::from_raw(JOB.swap(core::ptr::null_mut(), Ordering::Acquire)) });
        app().sb_sel_label.set_text(i18n::t(if moving { "Move failed" } else { "Paste failed" }));
        return;
    };
    app().copying = Some(Operation {
        sources,
        folder,
        moving,
        thread: Some(thread),
        timer: ui::set_timer(50, tick),
        started: anyos_std::sys::uptime_ms(),
        window: None,
        leaving: false,
    });
}

/// Close Finder. An unfinished copy is stopped and removed first.
pub fn leave() {
    match app().copying.as_mut() {
        Some(operation) => {
            operation.leaving = true;
            STOP.store(true, Ordering::Relaxed);
        }
        None => {
            super::unpacking::leave();
            ui::quit();
        }
    }
}

fn tick() {
    let Some(operation) = app().copying.as_mut() else { return };
    if FINISHED.load(Ordering::Acquire) {
        finish();
        return;
    }
    if operation.window.is_none() {
        if ASKING.load(Ordering::Relaxed) {
            operation.started = anyos_std::sys::uptime_ms();
            return;
        }
        if anyos_std::sys::uptime_ms().wrapping_sub(operation.started) < WINDOW_AFTER_MS {
            return;
        }
        operation.window = Some(show(operation));
    }
    let Some(shown) = &operation.window else { return };
    let current = CURRENT.load(Ordering::Relaxed) as usize;
    let name = operation.sources.get(current).and_then(|path| path.rsplit('/').next()).unwrap_or("");
    let text = if CHECKING.load(Ordering::Relaxed) {
        "Checking: {}"
    } else if operation.moving {
        "Moving: {}"
    } else {
        "Copying: {}"
    };
    let mut text = i18n::tf(text, &[&name]);
    shown.name.set_text(&text);
    let total = TOTAL.load(Ordering::Relaxed);
    if total == 0 {
        return;
    }
    let bytes = BYTES.load(Ordering::Relaxed).min(total);
    let mut amount = i18n::tf("{} of {}", &[&i18n::size(bytes), &i18n::size(total)]);
    if operation.sources.len() > 1 {
        amount.push_str(" · ");
        amount.push_str(&i18n::tf("{} of {} files", &[&current, &operation.sources.len()]));
    }
    shown.amount.set_text(&amount);
    shown.bar.set_state((bytes as u128 * 100 / total as u128) as u32);
    // The window can be behind Finder.
    text.push_str(" · ");
    text.push_str(&amount);
    app().sb_sel_label.set_text(&text);
}

fn show(operation: &Operation) -> Shown {
    let colors = ui::theme::colors();
    let title = if operation.moving { "Moving Files" } else { "Copying Files" };
    let window = ui::Window::new_with_flags(
        i18n::t(title),
        -1,
        -1,
        420,
        160,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    window.set_color(colors.window_bg);
    let label = |text: &str, y: i32, size: u32, color: u32| {
        let label = ui::Label::new(text);
        label.set_position(16, y);
        label.set_size(388, 18);
        label.set_font_size(size);
        label.set_text_color(color);
        window.add(&label);
        label
    };
    let name = label("", 16, 12, colors.text);
    label(&i18n::tf("To: {}", &[&operation.folder]), 38, 11, colors.text_secondary);
    let amount = label("", 60, 12, colors.text);
    let bar = ui::ProgressBar::new(0);
    bar.set_position(16, 84);
    bar.set_size(388, 18);
    window.add(&bar);
    let cancel = ui::Button::new(i18n::t("Cancel"));
    cancel.set_position(320, 114);
    cancel.set_size(84, 28);
    cancel.on_click(|_| STOP.store(true, Ordering::Relaxed));
    window.add(&cancel);
    window.on_close(|_| STOP.store(true, Ordering::Relaxed));
    Shown { window, name, amount, bar }
}

fn finish() {
    let s = app();
    let Some(mut operation) = s.copying.take() else { return };
    ui::kill_timer(operation.timer);
    drop(operation.thread.take());
    if let Some(shown) = operation.window.take() {
        shown.window.destroy();
    }
    if operation.leaving {
        super::unpacking::leave();
        ui::quit();
        return;
    }
    let done = SUCCEEDED.load(Ordering::Relaxed);
    let all = operation.sources.len() as u32;
    let stopped = STOP.load(Ordering::Relaxed) && done < all;
    if operation.moving && done == all {
        s.clipboard.moved(&operation.sources);
    }
    refresh_current();
    let declined = match DECLINED.load(Ordering::Relaxed) {
        0 => None,
        1 => Some("Cancelled"),
        2 => Some("Time expired. Nothing changed."),
        _ => Some("Another question is open. Try again later."),
    };
    let text = if let Some(reason) = declined {
        String::from(i18n::t(reason))
    } else if stopped {
        i18n::tf("{} files processed (cancelled)", &[&done])
    } else if all == 1 {
        String::from(i18n::t(match (operation.moving, done) {
            (true, 1) => "Moved",
            (true, _) => "Move failed",
            (false, 1) => "Pasted",
            (false, _) => "Paste failed",
        }))
    } else if done < all {
        anyos_std::format!("{} · {}", all - done, i18n::t("items failed"))
    } else {
        i18n::tf(if operation.moving { "{} files moved" } else { "{} files copied" }, &[&done])
    };
    s.sb_sel_label.set_text(&text);
}
