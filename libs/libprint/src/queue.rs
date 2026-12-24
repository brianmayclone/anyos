//! Brings PDF files to the print service, which may take seconds to answer.
use anyos_std::{i18n::t, printing, println, process::Thread, Box, Vec};
use core::cell::RefCell;
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
use libanyui_client::{kill_timer, set_timer, show_notification};

type Job = (Vec<u8>, u32);
/// The job of the thread, and how far it is.
static JOB: AtomicPtr<Job> = AtomicPtr::new(core::ptr::null_mut());
static STATE: AtomicU32 = AtomicU32::new(IDLE);
const IDLE: u32 = 0;
const BUSY: u32 = 1;
const SENT: u32 = 2;
const FAILED: u32 = 3;

struct Waiting {
    jobs: RefCell<(Vec<Job>, Option<u32>)>,
}
// Only the thread of the windows comes here, as with everything of the toolkit.
unsafe impl Sync for Waiting {}
static WAITING: Waiting = Waiting { jobs: RefCell::new((Vec::new(), None)) };

/// Prints a PDF file and tells the user how it went.
pub fn submit(file: Vec<u8>, copies: u32) {
    if file.len() > printing::MAX_PDF_BYTES {
        return show_notification(t("Not printed"), t("The document is too large for the printer."), None, 5000);
    }
    let mut waiting = WAITING.jobs.borrow_mut();
    waiting.0.push((file, copies.clamp(1, 8)));
    if waiting.1.is_none() {
        waiting.1 = Some(set_timer(100, || {
            if !tend() {
                if let Some(timer) = WAITING.jobs.borrow_mut().1.take() {
                    kill_timer(timer);
                }
            }
        }));
    }
}

/// Goes on with the jobs. False if there is none. A program that ends right
/// after printing calls this until then.
pub fn tend() -> bool {
    let state = STATE.load(Ordering::Acquire);
    if state == BUSY {
        return true;
    }
    STATE.store(IDLE, Ordering::Release);
    match state {
        SENT => show_notification(t("Print"), t("The document is on its way to the printer."), None, 5000),
        FAILED => show_notification(t("Not printed"), t("The printer did not take the document."), None, 5000),
        _ => {}
    }
    let mut waiting = WAITING.jobs.borrow_mut();
    if waiting.0.is_empty() {
        return false;
    }
    let job = waiting.0.remove(0);
    drop(waiting);
    JOB.store(Box::into_raw(Box::new(job)), Ordering::Release);
    STATE.store(BUSY, Ordering::Release);
    match Thread::spawn_with_stack(deliver, 128 * 1024, "print") {
        Ok(thread) => thread.detach(),
        Err(_) => deliver(),
    }
    true
}

fn deliver() {
    let job = JOB.swap(core::ptr::null_mut(), Ordering::AcqRel);
    if job.is_null() {
        return;
    }
    // The pointer comes from `Box::into_raw` above, and the swap took it for this thread alone.
    let (file, copies) = *unsafe { Box::from_raw(job) };
    let all = (0..copies).try_for_each(|_| printing::submit_pdf(&file).and_then(printing::release));
    if let Err(why) = all {
        println!("print: {}", why);
    }
    STATE.store(if all.is_ok() { SENT } else { FAILED }, Ordering::Release);
}
