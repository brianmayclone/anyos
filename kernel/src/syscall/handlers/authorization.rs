//! Interactive approval of a fixed system action. The requester never sees
//! credentials or receives a new UID, capability set, or transferable token.
use super::{
    helpers::{copy_to_user_bytes, copy_user_bytes},
    is_compositor, sys_desktop_session,
};
use crate::{
    fs::vfs::DRIVER_ASSISTANCE,
    sync::spinlock::Spinlock,
    task::{scheduler, users},
};

pub(crate) mod elevation;

// Do not let a 32-bit uptime wrap revive an expired approval.
pub(super) fn monotonic_ms() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        crate::arch::x86::pit::real_ms_since_boot()
    }
    #[cfg(target_arch = "aarch64")]
    {
        crate::arch::hal::timer_current_ticks64()
    }
}

const PENDING_MS: u64 = 90_000;
const ACTIVE_MS: u64 = 600_000;
pub(crate) const WAIT: u32 = 1;
pub(crate) const ALLOWED: u32 = 2;
const DENIED: u32 = 3;
pub(crate) const BUSY: u32 = 4;
pub(crate) const LINUX_RUNTIME: u32 = 1;
pub(crate) const WINDOWS_RUNTIME: u32 = 2;
/// Drivers that the owner of the computer built. They run in the kernel, so
/// every change needs an answer of its own, also from an administrator.
pub(crate) const OWN_DRIVERS: u32 = 7;
/// The applications of this computer, which every account starts.
pub(crate) const APPLICATIONS: u32 = 9;
/// Install, change or remove Linux packages.
const LINUX_PACKAGES: u32 = 3;
pub(crate) const INSTALL_DRIVER: u32 = 7;
pub(crate) const REMOVE_DRIVER: u32 = 8;
/// Drivers from outside are tried on this computer. Everybody is asked.
pub(crate) const DRIVER_VISIT: u32 = 10;
/// Set up LXE and install the program that needs it, with one answer.
pub(crate) const LINUX_SETUP: u32 = 11;
/// Only this program asks for them.
const DRIVERCTL: u32 = 13;
/// LXE Manager, App Store and LXE; and WXE. See `protected::system_image`.
const LINUX_TOOLS: [u32; 3] = [1, 2, 4];
const WINDOWS_TOOL: u32 = 5;
/// What the question is about, a text that ends with 0.
type Subject = [u8; 128];
const NO_SUBJECT: Subject = [0; 128];
/// A foreign program wants to start commands of anyOS, see `task::commands`.
/// Only the kernel asks this, and the answer needs no password.
const COMMANDS: u32 = 14;

#[derive(Clone, Copy, PartialEq)]
struct Owner {
    tid: u32,
    address_space: u64,
    uid: u16,
    session: u32,
}

impl Owner {
    fn current() -> Option<Self> {
        let session = sys_desktop_session(0);
        let uid = scheduler::current_thread_uid();
        if session == 0 || session as u16 != uid || users::windows_setup::is_current() {
            return None;
        }
        Some(Self {
            tid: scheduler::current_tid(),
            address_space: scheduler::current_thread_page_directory()?.as_u64(),
            uid,
            session,
        })
    }

    /// The program of a visit, during which nobody is signed in.
    #[cfg(feature = "kept-drivers")]
    fn visit() -> Option<Self> {
        let there = users::driver_visit::is_current()
            && scheduler::current_system_image() == DRIVER_ASSISTANCE
            && sys_desktop_session(0) == 0;
        there.then_some(Self {
            tid: scheduler::current_tid(),
            address_space: scheduler::current_thread_page_directory()?.as_u64(),
            uid: scheduler::current_thread_uid(),
            session: 0,
        })
    }
}

#[derive(Clone, Copy)]
struct Request {
    owner: Owner,
    action: u32,
    image: u32,
    id: u32,
    state: u32,
    since: u64,
    failures: u8,
    subject: Subject,
    /// What the subject has no room for. Nobody sees it, and it has to match.
    about: [u8; 32],
}

impl Request {
    fn live(&self, session: u32, now: u64) -> bool {
        let ttl = if self.state == ALLOWED {
            ACTIVE_MS
        } else {
            PENDING_MS
        };
        self.owner.session == session && now.wrapping_sub(self.since) < ttl
    }
}

struct Queue {
    sequence: u32,
    slots: [Option<Request>; 8],
}

static QUEUE: Spinlock<Queue> = Spinlock::new(Queue {
    sequence: 0,
    slots: [None; 8],
});

pub(crate) fn administrator(uid: u16, gid: u16) -> bool {
    uid == 0 || gid == 0 || users::is_member(uid, 0)
}

/// Whether the caller is an administrator already.
pub(super) fn existing_right() -> bool {
    if users::windows_setup::is_current() {
        return false;
    }
    let (uid, gid, limits) = scheduler::current_thread_credentials();
    // Rights that a program has given up do not come back here.
    administrator(uid, gid) && !limits.denies(crate::task::restriction::ADMINISTRATORS)
}

/// Whether nobody has to be asked.
fn unasked(action: u32) -> bool {
    if action == DRIVER_VISIT {
        return false;
    }
    if scope(action) == OWN_DRIVERS {
        return scheduler::current_thread_uid() == 0 && existing_right();
    }
    existing_right()
}

fn scope(action: u32) -> u32 {
    match action {
        1 | 3 | 4 | 5 | LINUX_SETUP => LINUX_RUNTIME,
        2 | 6 => WINDOWS_RUNTIME,
        INSTALL_DRIVER | REMOVE_DRIVER => OWN_DRIVERS,
        APPLICATIONS => APPLICATIONS,
        DRIVER_VISIT if cfg!(feature = "driver-visit") => DRIVER_VISIT,
        _ => 0,
    }
}

pub(crate) fn allowed(action: u32) -> bool {
    unasked(action) || granted(|r| scope(r.action) == action)
}

/// Whether the caller may change `/Applications`. The tools of LXE publish the
/// programs of an approved installation there. WXE brings the start menu of
/// Windows there after every installer, which an account may run for itself.
pub(crate) fn applications() -> bool {
    if allowed(APPLICATIONS) {
        return true;
    }
    if scheduler::current_thread_abi() != crate::task::abi::AbiPersonality::AnyOs {
        return false;
    }
    scheduler::current_system_image() == WINDOWS_TOOL
        || granted(|r| scope(r.action) == LINUX_RUNTIME && LINUX_TOOLS.contains(&r.image))
}

/// Whether this is LXE while it may change the Linux environment. The grant
/// belongs to one thread, so programs that LXE starts are not included.
pub(crate) fn linux_tool() -> bool {
    scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::AnyOs
        && LINUX_TOOLS.contains(&scheduler::current_system_image())
        && allowed(LINUX_RUNTIME)
}

/// Whether driverctl may make this change to this driver.
pub(crate) fn driver_change(action: u32, name: &str) -> bool {
    let same = |r: &Request| r.action == action && r.subject.split(|&b| b == 0).next() == Some(name.as_bytes());
    scheduler::current_system_image() == DRIVERCTL && (unasked(action) || granted(same))
}

/// Whether a visit may begin.
#[cfg(feature = "driver-visit")]
pub(crate) fn driver_visit() -> bool {
    scheduler::current_system_image() == DRIVER_ASSISTANCE && allowed(DRIVER_VISIT)
}

/// An answer is good for one change, whether it worked or not.
pub(crate) fn spend(action: u32) {
    let Some(owner) = Owner::current() else { return };
    for slot in &mut QUEUE.lock().slots {
        if slot.is_some_and(|r| r.owner == owner && r.action == action) {
            *slot = None;
        }
    }
}

fn granted(fits: impl Fn(&Request) -> bool) -> bool {
    let Some(owner) = Owner::current() else {
        return false;
    };
    let now = monotonic_ms();
    QUEUE.lock().slots.iter().flatten().any(|r| {
        r.owner == owner
            && fits(r)
            && r.state == ALLOWED
            && r.live(owner.session, now)
    })
}

/// Only the native LXE package tool may delegate a cache refresh to its
/// directly spawned Debian helper. The child never obtains its own grant.
pub(crate) fn cache_worker(executables: &[&str]) -> bool {
    if !scheduler::current_thread_abi().is_linux() {
        return false;
    }
    let mut root = [0; 256];
    let len = scheduler::current_thread_linux_rootfs(&mut root);
    if root.get(..len) != Some(b"/System/var/lxe/rootfs") {
        return false;
    }
    let Some(child) = Owner::current() else {
        return false;
    };
    let Some(exe) = scheduler::thread_linux_exe(child.tid) else {
        return false;
    };
    if !executables.contains(&exe.as_ref()) {
        return false;
    }
    let parent = scheduler::current_parent_tid();
    let Some(pd) = scheduler::thread_page_directory(parent) else {
        return false;
    };
    let owner = Owner {
        tid: parent,
        address_space: pd.as_u64(),
        ..child
    };
    let now = monotonic_ms();
    QUEUE.lock().slots.iter().flatten().any(|r| {
        r.owner == owner
            && matches!(r.image, 2 | 4)
            && matches!(r.action, 1 | 3 | 4 | LINUX_SETUP)
            && r.state == ALLOWED
            && r.live(owner.session, now)
    })
}

/// Check, request, poll and release always refer to the current thread.
/// Compositor-only operations use an opaque sequence number to reject stale replies.
pub fn dispatch(op: u32, arg: u32, ptr: u64) -> u32 {
    if op >= 4 {
        if !is_compositor() {
            return 0;
        }
        return dialog(op, arg, ptr);
    }
    if scope(arg) == 0 || scheduler::current_thread_abi() != crate::task::abi::AbiPersonality::AnyOs
    {
        return 0;
    }
    if unasked(arg) {
        return ALLOWED;
    }
    let Some(owner) = Owner::current() else {
        return DENIED;
    };
    let now = monotonic_ms();
    let image = scheduler::current_system_image();
    let mut subject: Subject = NO_SUBJECT;
    if arg == DRIVER_VISIT && image != DRIVER_ASSISTANCE {
        return DENIED;
    }
    if op == 1 && scope(arg) == OWN_DRIVERS {
        // The prompt shows the name, so it must not hold anything else.
        let Some(name) = copy_user_bytes(ptr, 64, 64) else { return DENIED };
        let end = name.iter().position(|&b| b == 0).unwrap_or(64);
        let plain = name[..end].iter().all(|b| b.is_ascii_alphanumeric() || *b == b'-');
        if image != DRIVERCTL || !plain || !(1..64).contains(&end) {
            return DENIED;
        }
        subject[..end].copy_from_slice(&name[..end]);
    }
    // LXE names the packages it is about to change. An empty text asks in general.
    if op == 1 && matches!(arg, LINUX_PACKAGES | LINUX_SETUP) && LINUX_TOOLS.contains(&image) {
        if let Some(name) = copy_user_bytes(ptr, 64, 64) {
            let end = name.iter().position(|&b| b == 0).unwrap_or(64);
            let plain = name[..end.min(64)]
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b" +.-".contains(b));
            if plain && end < 64 {
                subject[..end].copy_from_slice(&name[..end]);
            }
        }
    }
    // Recover slots left behind by a killed process, without nesting locks.
    if op == 1 {
        let snapshot = QUEUE.lock().slots;
        for r in snapshot.iter().flatten() {
            if scheduler::thread_page_directory(r.owner.tid).map(|p| p.as_u64())
                != Some(r.owner.address_space)
            {
                for slot in &mut QUEUE.lock().slots {
                    if slot.is_some_and(|candidate| candidate.id == r.id) {
                        *slot = None;
                    }
                }
            }
        }
    }
    let mut q = QUEUE.lock();
    for slot in &mut q.slots {
        if let Some(r) = slot {
            if !r.live(owner.session, now) {
                *slot = None;
            } else if r.owner == owner && r.action == arg {
                if op == 1 && r.subject != subject {
                    return DENIED;
                }
                let state = r.state;
                if op == 3 || (op == 2 && state == DENIED) {
                    *slot = None;
                }
                return state;
            }
        }
    }
    if op != 1 {
        return DENIED;
    }
    enqueue(&mut q, owner, arg, image, subject, [0; 32])
}

fn enqueue(q: &mut Queue, owner: Owner, action: u32, image: u32, subject: Subject, about: [u8; 32]) -> u32 {
    let Some(i) = q.slots.iter().position(Option::is_none) else {
        return BUSY;
    };
    q.sequence = q.sequence.wrapping_add(1).max(1);
    q.slots[i] = Some(Request {
        owner,
        action,
        image,
        id: q.sequence,
        state: WAIT,
        since: monotonic_ms(),
        failures: 0,
        subject,
        about,
    });
    WAIT
}

/// The program of a visit asks an administrator whether the drivers in
/// `question` may stay. It cannot use the system call above, and the kernel
/// writes the question. The first call asks, later ones tell how it stands.
/// `about` stands for the files, so that none is exchanged after the answer.
#[cfg(feature = "kept-drivers")]
pub(crate) fn keep_drivers(question: &str, about: [u8; 32]) -> u32 {
    let Some(owner) = Owner::visit() else { return DENIED };
    let mut subject: Subject = NO_SUBJECT;
    match subject.get_mut(..question.len()) {
        Some(place) if (1..64).contains(&question.len()) => place.copy_from_slice(question.as_bytes()),
        _ => return DENIED,
    }
    let now = monotonic_ms();
    let mut q = QUEUE.lock();
    for slot in &mut q.slots {
        let Some(r) = slot else { continue };
        if r.owner != owner {
            continue;
        }
        let state = r.state;
        // Another question, or an answer that is too old
        if r.subject != subject || r.about != about || !r.live(0, now) {
            *slot = None;
        } else {
            if state == DENIED {
                *slot = None;
            }
            return state;
        }
    }
    enqueue(&mut q, owner, INSTALL_DRIVER, DRIVER_ASSISTANCE, subject, about)
}

/// Whether an administrator has agreed to exactly this. Good for one time.
#[cfg(feature = "kept-drivers")]
pub(crate) fn drivers_may_stay(question: &str, about: &[u8; 32]) -> bool {
    let Some(owner) = Owner::visit() else { return false };
    let now = monotonic_ms();
    let mut allowed = false;
    for slot in &mut QUEUE.lock().slots {
        if let Some(r) = slot.filter(|r| r.owner == owner) {
            let same = r.subject.split(|&b| b == 0).next() == Some(question.as_bytes()) && r.about == *about;
            allowed |= r.action == INSTALL_DRIVER && r.state == ALLOWED && same && r.live(0, now);
            *slot = None;
        }
    }
    allowed
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Answer {
    Waiting,
    Once,
    Always,
    No,
}

/// Asks the user of `session` whether the program `start` may start commands.
/// Later calls tell how it stands. The question goes when its thread does.
pub(crate) fn ask_commands(start: u64, uid: u16, session: u32, always: bool, question: &str) -> Answer {
    let Some(owner) = commands_owner(uid, session) else { return Answer::No };
    let mut subject = NO_SUBJECT;
    let mut end = question.len().min(subject.len() - 1);
    while !question.is_char_boundary(end) {
        end -= 1;
    }
    subject[..end].copy_from_slice(&question.as_bytes()[..end]);
    let mut about = [0; 32];
    about[..8].copy_from_slice(&start.to_le_bytes());
    let now = monotonic_ms();
    let mut q = QUEUE.lock();
    for slot in &mut q.slots {
        let Some(r) = slot else { continue };
        if !r.live(session, now) {
            *slot = None;
        } else if r.owner == owner && r.action == COMMANDS {
            // An ended program had the same numbers.
            if r.about[..8] != about[..8] {
                *slot = None;
                continue;
            }
            let answer = match r.state {
                WAIT => return Answer::Waiting,
                ALLOWED if r.about[8] == 2 && always => Answer::Always,
                ALLOWED => Answer::Once,
                _ => Answer::No,
            };
            *slot = None;
            return answer;
        }
    }
    match enqueue(&mut q, owner, COMMANDS, always as u32, subject, about) {
        WAIT | BUSY => Answer::Waiting,
        _ => Answer::No,
    }
}

/// Another process of the same program has the answer already.
pub(crate) fn forget_commands(uid: u16, session: u32) {
    let Some(owner) = commands_owner(uid, session) else { return };
    for slot in &mut QUEUE.lock().slots {
        if slot.is_some_and(|r| r.owner == owner && r.action == COMMANDS) {
            *slot = None;
        }
    }
}

fn commands_owner(uid: u16, session: u32) -> Option<Owner> {
    let address_space = scheduler::current_thread_page_directory()?.as_u64();
    Some(Owner { tid: scheduler::current_tid(), address_space, uid, session })
}

fn dialog(op: u32, id: u32, ptr: u64) -> u32 {
    let session = sys_desktop_session(0);
    let now = monotonic_ms();
    let Some(request) = QUEUE
        .lock()
        .slots
        .iter()
        .flatten()
        .find(|r| r.state == WAIT && r.live(session, now) && (op == 4 || r.id == id))
        .copied()
    else {
        return 0;
    };
    if scheduler::thread_page_directory(request.owner.tid).map(|p| p.as_u64())
        != Some(request.owner.address_space)
    {
        let mut q = QUEUE.lock();
        for slot in &mut q.slots {
            if slot.is_some_and(|r| r.id == request.id) {
                *slot = None;
            }
        }
        return 0;
    }
    if op == 4 {
        let mut body = [0; 16];
        body[..4].copy_from_slice(&request.id.to_le_bytes());
        body[4..8].copy_from_slice(&request.action.to_le_bytes());
        body[8..12].copy_from_slice(&request.owner.tid.to_le_bytes());
        body[12..].copy_from_slice(&request.image.to_le_bytes());
        return copy_to_user_bytes(ptr, &body, body.len()) as u32;
    }
    if op == 7 {
        return copy_to_user_bytes(ptr, &request.subject, request.subject.len()) as u32;
    }
    if op == 8 {
        return if request.action == elevation::ELEVATE { elevation::shown(request.id, request.owner.uid, ptr) } else { 0 };
    }
    // A password answers no question about commands, and no other question
    // goes without one.
    let commands = request.action == COMMANDS;
    if !matches!((op, ptr, commands), (5, ..) | (6, _, false) | (9, 1 | 2, true)) {
        return 0;
    }
    // Other open questions do not offer further tries.
    if op == 6 && request.action == elevation::ELEVATE && elevation::paused(request.owner.uid, now) {
        return dialog(5, id, 0);
    }
    // Never hold the queue lock over a user copy, password hash or scheduler request.
    let answers = if op == 6 { authenticate(ptr) } else { None };
    let verified = match answers {
        _ if op == 9 => true,
        Some(uid) if request.action == elevation::ELEVATE => elevation::accepted(request.owner.uid, uid),
        found => found.is_some(),
    };
    if op == 6 && request.action == elevation::ELEVATE {
        elevation::answered(request.owner.uid, verified);
    }
    let now = monotonic_ms();
    let session = sys_desktop_session(0);
    let mut q = QUEUE.lock();
    let Some(r) = q.slots.iter_mut().flatten().find(|r| {
        r.id == id && r.state == WAIT && r.owner == request.owner && r.live(session, now)
    }) else {
        return 0;
    };
    if verified {
        r.state = ALLOWED;
        r.since = now;
        if commands {
            r.about[8] = ptr as u8;
        }
    } else {
        r.failures += 1;
        if op == 5 || r.failures >= 3 {
            r.state = DENIED;
        }
    }
    r.state
}

/// The administrator whose name and password these are
fn authenticate(ptr: u64) -> Option<u16> {
    let mut buf = copy_user_bytes(ptr, 160, 160)?;
    fn field(bytes: &[u8]) -> Option<&str> {
        core::str::from_utf8(&bytes[..bytes.iter().position(|&b| b == 0)?]).ok()
    }
    let ok = field(&buf[..32])
        .zip(field(&buf[32..]))
        .and_then(|(name, password)| users::authenticate(name, password))
        .filter(|&(uid, gid)| administrator(uid, gid))
        .map(|(uid, _)| uid);
    for byte in &mut buf {
        unsafe { core::ptr::write_volatile(byte, 0) };
    }
    ok
}
