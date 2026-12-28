//! What the window shows and the visit reports.
use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use libassist::message::Phase;

use crate::lock::Lock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    /// By the person in front of this computer.
    Here,
    /// By the developer, or the time was over.
    There,
    WrongNumber,
    /// The kernel could not keep the visit.
    NotKept,
    /// Nobody allowed it with a password.
    NotAllowed,
    NoNetwork,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Step {
    Consent,
    /// Not plugged in, or nobody knows.
    Power,
    Number,
    /// The question of the system is on the screen.
    Asking,
    Connecting,
    /// This session ends, the visit goes on in its own.
    SigningOut,
    /// What is being done, and the name of the device.
    Visit(Phase, String),
    /// Everything is done: devices, and whether they work now. It stays until
    /// somebody confirms.
    Finished(Vec<(String, bool)>),
    /// The network is away for a moment.
    Interrupted,
    Over(Why),
}

static STEP: Lock<Step> = Lock::new(Step::Consent);
static SENT: AtomicU8 = AtomicU8::new(0);
static END: AtomicBool = AtomicBool::new(false);
static CONFIRMED: AtomicBool = AtomicBool::new(false);
static WORKING: AtomicBool = AtomicBool::new(false);
static OWN: AtomicBool = AtomicBool::new(false);

/// The visit has the computer for itself, without a desktop around it.
pub fn own_session() -> bool {
    OWN.load(Ordering::Acquire)
}
pub fn set_own_session() {
    OWN.store(true, Ordering::Release);
    STEP.with(|s| *s = Step::Connecting);
}

pub fn step() -> Step {
    STEP.with(|s| s.clone())
}
/// Nothing follows the end.
pub fn set(step: Step) {
    STEP.with(|s| {
        if !matches!(s, Step::Over(_)) {
            *s = step;
        }
    });
}
/// Before another number is tried.
pub fn begin() {
    STEP.with(|s| *s = Step::Asking);
    END.store(false, Ordering::Release);
}

/// The person has read the results. The computer restarts as soon as the other
/// side knows it.
pub fn confirm() {
    CONFIRMED.store(true, Ordering::Release);
    end();
}
pub fn confirmed() -> bool {
    CONFIRMED.load(Ordering::Acquire)
}

/// The person wants it to end. The window shows it at once.
pub fn end() {
    set(Step::Over(Why::Here));
    END.store(true, Ordering::Release);
}
pub fn ending() -> bool {
    END.load(Ordering::Acquire)
}

pub fn set_working(on: bool) {
    WORKING.store(on, Ordering::Release);
}
/// The other side may not know yet that it is over.
pub fn working() -> bool {
    WORKING.load(Ordering::Acquire)
}

/// Kinds of data that left this computer, for one short line.
pub const DEVICES: u8 = 1;
pub const MESSAGES: u8 = 2;

pub fn add_sent(kind: u8) {
    SENT.fetch_or(kind, Ordering::Relaxed);
}
pub fn sent() -> u8 {
    SENT.load(Ordering::Relaxed)
}

/// Back to the number after a failure.
pub fn again() {
    if !working() {
        STEP.with(|s| *s = Step::Number);
    }
}
