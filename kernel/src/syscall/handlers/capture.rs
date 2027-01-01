// SPDX-License-Identifier: MIT
//! Session-scoped recording. CAP_AUDIO, CAP_CAMERA or CAP_DISPLAY permits a
//! request, never consent.
//! The compositor binds its own trusted audiomon child for the current
//! desktop. A request can only be approved by that exact thread and PD.
//! Microphone, camera, screen and the sound of the system have a place each, with their own consent and
//! indicator. A video with sound therefore asks twice.
use super::{helpers::copy_to_user_bytes, is_compositor, sys_desktop_session, sys_uptime_ms};
use crate::drivers::usb::{guest, xhci::microphone};
use crate::task::scheduler;
use alloc::vec::Vec;
use crate::{drivers::audio::{hda::input, mixer}, sync::spinlock::Spinlock};

#[cfg(not(anyos_test_uvc))]
use crate::drivers::usb::xhci::camera;
#[cfg(anyos_test_uvc)]
#[path = "capture/synthetic.rs"]
mod camera;

#[path = "capture/asker.rs"]
pub(crate) mod asker;
#[path = "capture/linux.rs"]
pub(crate) mod linux;
#[path = "capture/screen.rs"]
pub(crate) mod screen;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity {
    tid: u32,
    pd: u64,
}

struct Request {
    owner: Identity,
    id: u32,
    asker: asker::Asker,
    active: bool,
    updated: u32,
    camera: Option<camera::Device>,
    visible: bool,
    stream: Option<camera::Camera>,
    microphone: Option<microphone::Device>,
    recording: Option<microphone::Stream>,
}

struct Capture {
    session: u32,
    broker: Option<Identity>,
    next_id: u32,
    requests: [Option<Request>; 4],
    /// Threads that have read a USB microphone or camera and have not ended. An
    /// older one may still be in a call when its place is given to another.
    openers: [u32; 8],
}

impl Capture {
    fn opens(&mut self, tid: u32) {
        if !self.openers.contains(&tid) {
            // With more than that, the next program that opens the device of
            // the oldest one switches it off.
            let at = self.openers.iter().position(|t| *t == 0).unwrap_or_else(|| {
                self.openers.rotate_left(1);
                self.openers.len() - 1
            });
            self.openers[at] = tid;
        }
    }

    fn opener_ended(&mut self, tid: u32) {
        self.openers.iter_mut().filter(|t| **t == tid).for_each(|t| *t = 0);
    }
}

const MICROPHONE: usize = 0;
const CAMERA: usize = 1;
const SCREEN: usize = 2;
/// What all programs play together
const SOUND: usize = 3;
const PLACES: [usize; 4] = [MICROPHONE, CAMERA, SCREEN, SOUND];

/// Number, thread, name and place of a request, for the monitor
const ANSWER: usize = 8 + asker::NAME + asker::PLACE;

const SOUND_ASK: u32 = 29;
const SOUND_READ: u32 = 30;
const SOUND_END: u32 = 31;
/// Instead of a number of bytes: nobody plays, so this is a pause and not late.
const PAUSE: usize = 1;

/// Sound on its way to a program. It never stays behind on the stack of the
/// kernel, least of all when the grant ends while the device is read.
struct Sound([u8; 4096]);

impl Drop for Sound {
    fn drop(&mut self) {
        // SAFETY: a valid array of bytes. A plain write to memory that is
        // about to go away could be left out.
        unsafe { core::ptr::write_volatile(&mut self.0, [0; 4096]) };
    }
}

// Drop fields in declaration order. Retire the USB stream and the buffer of
// the system sound after releasing the grant lock, including during logout, revocation and process exit.
struct Locked {
    guard: crate::sync::spinlock::SpinlockGuard<'static, Capture>,
    retired: Option<microphone::Stream>,
    camera: Option<camera::Camera>,
    sound: Vec<u8>,
}

impl core::ops::Deref for Locked {
    type Target = Capture;
    fn deref(&self) -> &Capture {
        &self.guard
    }
}

impl core::ops::DerefMut for Locked {
    fn deref_mut(&mut self) -> &mut Capture {
        &mut self.guard
    }
}

fn lock() -> Locked {
    Locked {
        guard: STATE.lock(),
        retired: None,
        camera: None,
        sound: Vec::new(),
    }
}

impl Locked {
    fn revoke(&mut self, place: usize) {
        if let Some(r) = self.requests[place].take() {
            if place == MICROPHONE && r.active && r.microphone.is_none() {
                input::stop();
            }
            if place == SOUND && r.visible {
                self.sound = mixer::listen(Vec::new());
            }
            if r.recording.is_some() {
                self.retired = r.recording;
            }
            if r.stream.is_some() {
                self.camera = r.stream;
            }
        }
    }
    fn reset(&mut self) {
        PLACES.into_iter().for_each(|place| self.revoke(place));
        self.broker = None;
        self.session = 0;
    }
}

pub(crate) fn usb_removed(port: u8) {
    let mut state = lock();
    if state.requests[MICROPHONE]
        .as_ref()
        .and_then(|r| r.microphone)
        .is_some_and(|d| d.port == port)
    {
        state.revoke(MICROPHONE);
    }
}

static STATE: Spinlock<Capture> = Spinlock::new(Capture {
    session: 0,
    broker: None,
    next_id: 0,
    requests: [None, None, None, None],
    openers: [0; 8],
});

pub(crate) fn logout() {
    lock().reset();
}

pub(crate) fn exit(tid: u32) {
    if revoke_all(tid) && scheduler::has_ended(tid) {
        // During a call the thread itself has the stream, and not its request.
        // It is called again for a thread that still has to leave its processor.
        crate::drivers::usb::xhci::left(tid);
        lock().opener_ended(tid);
    }
}

/// Whether the thread may have left a USB device switched on
fn revoke_all(tid: u32) -> bool {
    let mut state = lock();
    let opener = state.openers.contains(&tid);
    if state.broker.is_some_and(|b| b.tid == tid) {
        state.reset();
        return opener;
    }
    for place in PLACES {
        if state.requests[place].as_ref().is_some_and(|r| r.owner.tid == tid) {
            state.revoke(place);
        }
    }
    opener
}

pub(crate) fn control(cmd: u32, arg: u64, value: u32) -> u32 {
    run(cmd, arg, value).unwrap_or(u32::MAX)
}

/// Whether a recording could be asked for. Nothing is opened or asked.
pub(crate) fn microphone_present() -> bool {
    input::available() || microphone::select().is_some()
}

/// The session of the caller, if someone is there to answer its questions. Also
/// for the Linux programs of root, so they may ask for a USB device as well.
pub(crate) fn watched() -> Option<u32> {
    let session = sys_desktop_session(0);
    if !linux::may_ask(session) {
        return None;
    }
    let state = lock();
    (state.session == session && state.broker.is_some()).then_some(session)
}

/// Whether this request is about to record the sound of the system.
fn sound_starts(id: u64) -> bool {
    lock().requests[SOUND].as_ref().is_some_and(|r| r.id as u64 == id && r.active && !r.visible)
}

fn run(cmd: u32, arg: u64, value: u32) -> Option<u32> {
    let session = sys_desktop_session(0);
    let own = session != 0 && session as u16 == scheduler::current_thread_uid();
    // Microphone, camera and sound also for the Linux programs of root.
    if !own && !(linux::for_root(cmd) && linux::may_ask(session)) {
        return None;
    }
    // Which camera a request would offer. Nothing is opened or asked for.
    if cmd == 22 {
        let Some(device) = camera::select() else { return Some(0) };
        return (value == 16 && copy_to_user_bytes(arg, &describe(&device.mode, 0), 16)).then_some(16);
    }
    if cmd == 16 {
        if !is_compositor() {
            return None;
        }
        let tid = u32::try_from(arg).ok()?;
        let pd = scheduler::thread_page_directory(tid)?.as_u64();
        let mut state = lock();
        state.reset();
        state.broker = Some(Identity { tid, pd });
        state.session = session;
        return Some(0);
    }
    let caller = Identity {
        tid: scheduler::current_tid(),
        pd: scheduler::current_thread_page_directory()?.as_u64(),
    };
    let asker = if matches!(cmd, 11 | 18 | screen::ASK | SOUND_ASK) {
        Some(asker::Asker::current(arg, value)?)
    } else {
        None
    };
    let selected_mic = if cmd == 11 && !input::available() {
        Some(microphone::select()?)
    } else {
        None
    };
    let selected = if cmd == 18 {
        Some(camera::select()?)
    } else {
        None
    };
    // Allocated before the locks and, declared before them, freed after them.
    let mut sound = if cmd == 17 && sound_starts(arg) { mixer::recording_buffer() } else { Vec::new() };
    let mut state = lock();
    // Sample after locking. A preempted monitor poll must not mistake a
    // newer reader timestamp for an entire wrap of idle time.
    let now = sys_uptime_ms();
    if state.session != session {
        return None;
    }
    let broker = state.broker?;
    for place in PLACES {
        if state.requests[place]
            .as_ref()
            .is_some_and(|r| now.wrapping_sub(r.updated) > if r.active { 5000 } else { 30000 })
        {
            state.revoke(place);
        }
    }
    // The same monitor asks whether a virtual machine may have a USB device.
    if matches!(cmd, 23..=25) {
        drop(state);
        if caller != broker {
            return None;
        }
        if cmd == 24 {
            let id = u32::try_from(arg).ok()?;
            return (value <= 1 && guest::decide(session, id, value == 1)).then_some(0);
        }
        if cmd == 25 {
            let Some(name) = guest::lost() else { return Some(0) };
            return (value == 48 && copy_to_user_bytes(arg, &name, 48)).then_some(48);
        }
        let Some(question) = guest::question(session) else { return Some(0) };
        return (value == 88 && copy_to_user_bytes(arg, &question, 88)).then_some(88);
    }
    let place = match cmd {
        11..=13 => MICROPHONE,
        18..=21 => CAMERA,
        screen::ASK..=screen::END => SCREEN,
        SOUND_ASK..=SOUND_END => SOUND,
        // The monitor asks for each place, and names a request by its number.
        14 => match value {
            40 => MICROPHONE,
            41 => CAMERA,
            42 => SCREEN,
            43 => SOUND,
            _ => return None,
        },
        15 | 17 => (state.requests.iter())
            .position(|r| r.as_ref().is_some_and(|r| r.id as u64 == arg))?,
        _ => return None,
    };
    if matches!(cmd, 11 | 18 | screen::ASK | SOUND_ASK) {
        if state.requests[place].is_some() || caller == broker {
            return None;
        }
        state.next_id = state.next_id.wrapping_add(1).max(1);
        let id = state.next_id;
        state.requests[place] = Some(Request {
            owner: caller,
            id,
            asker: asker?,
            active: false,
            updated: now,
            camera: selected,
            visible: false,
            stream: None,
            microphone: selected_mic,
            recording: None,
        });
        return Some(0);
    }
    let r = state.requests[place].as_mut()?;
    match cmd {
        12 if caller == r.owner && value >= 4 => {
            if !r.active {
                return Some(0);
            }
            if !r.visible {
                return Some(0);
            }
            let most = (value as usize).min(4096);
            if let Some(device) = r.microphone {
                let mut sound = Sound([0; 4096]);
                let buf = &mut sound.0;
                let id = r.id;
                let existing = r.recording.take();
                state.opens(caller.tid);
                drop(state);
                // No USB waits under the grant lock. Re-check the grant
                // before queueing work and before delivering any samples.
                let mut stream = match existing {
                    Some(m) => m,
                    None => match microphone::Stream::open(device, now) {
                        Ok(m) => m,
                        Err(_) => {
                            revoke_if_current(id);
                            return None;
                        }
                    },
                };
                if !current(id, caller) {
                    return None;
                }
                let Some(n) = stream.read(&mut buf[..most], now) else {
                    revoke_if_current(id);
                    return None;
                };
                let mut state = lock();
                let r = state.requests[place].as_mut()?;
                if r.id != id || r.owner != caller || !r.active || !r.visible {
                    return None;
                }
                r.updated = sys_uptime_ms();
                r.recording = Some(stream);
                drop(state);
                if n > 0 && (!current(id, caller) || !copy_to_user_bytes(arg, &buf[..n], 4096)) {
                    revoke_if_current(id);
                    return None;
                }
                return Some(n as u32);
            }
            let id = r.id;
            r.updated = now;
            read_unlocked(state, id, caller, arg, |buf| input::read(&mut buf[..most], now))
        }
        // The caller reads the picture itself, right after this.
        screen::CHECK if caller == r.owner => {
            let allowed = r.active && r.visible;
            if allowed {
                r.updated = now;
            }
            Some(allowed as u32)
        }
        SOUND_READ if caller == r.owner && value >= 4 => {
            if !r.active || !r.visible {
                return Some(0);
            }
            r.updated = now;
            let id = r.id;
            let most = (value as usize).min(4096);
            read_unlocked(state, id, caller, arg, |buf| {
                Some(mixer::heard(&mut buf[..most]).unwrap_or(PAUSE))
            })
        }
        13 | 21 | screen::END | SOUND_END if caller == r.owner => {
            state.revoke(place);
            Some(0)
        }
        14 if caller == broker => {
            let mut buf = [0; ANSWER];
            buf[..4].copy_from_slice(&r.id.to_le_bytes());
            buf[4..8].copy_from_slice(&r.owner.tid.to_le_bytes());
            let (name, place_of) = buf[8..].split_at_mut(asker::NAME);
            r.asker.fill(name, place_of);
            let mode = 1 + u32::from(r.active) + 2 * place as u32;
            drop(state);
            copy_to_user_bytes(arg, &buf, ANSWER).then_some(mode)
        }
        15 if caller == broker => {
            if value == 0 {
                state.revoke(place);
                return Some(0);
            }
            if value != 1 || r.active {
                return None;
            }
            if place == MICROPHONE && r.microphone.is_none() && input::start(now).is_none() {
                state.revoke(place);
                return None;
            }
            r.active = true;
            r.updated = now;
            Some(0)
        }
        // The trusted monitor must confirm that the capture indicator
        // has been published before the first USB transfer and before any
        // sound of the system is kept.
        17 if caller == broker && r.active => {
            if place == SOUND && !r.visible {
                if sound.is_empty() {
                    return None;
                }
                sound = mixer::listen(sound);
            }
            r.visible = true;
            Some(0)
        }
        19 | 20 if caller == r.owner => {
            let device = r.camera?;
            if !r.active || !r.visible {
                return Some(0);
            }
            let id = r.id;
            let existing = r.stream.take();
            state.opens(caller.tid);
            // The grant lock never spans USB waits, allocation, or a copy
            // into userspace. A grant can disappear while a transfer runs.
            drop(state);
            let opened = match existing {
                Some(s) => Ok(s),
                None => camera::Camera::open(device),
            };
            let Ok(mut stream) = opened else {
                revoke_if_current(id);
                return None;
            };
            let result = if cmd == 19 {
                let info = describe(&device.mode, stream.frame_size() as u32);
                if !current(id, caller) {
                    return None;
                }
                (value == 16 && copy_to_user_bytes(arg, &info, 16)).then_some(16)
            } else if (value as usize) < stream.frame_size() {
                None
            } else {
                if !current(id, caller) {
                    return None;
                }
                match stream.next() {
                    Ok(Some(frame)) if current(id, caller) => {
                        copy_to_user_bytes(arg, frame, value as usize).then_some(frame.len() as u32)
                    }
                    Ok(None) => Some(0),
                    _ => {
                        revoke_if_current(id);
                        return None;
                    }
                }
            };
            let mut state = lock();
            let r = state.requests[place].as_mut()?;
            if r.id != id || r.owner != caller {
                return None;
            }
            r.stream = Some(stream);
            if result.is_some() {
                r.updated = sys_uptime_ms();
            }
            result
        }
        _ => None,
    }
}

/// Format, size, interval and bytes of a frame, 0 before the camera is open
fn describe(mode: &[u8], bytes: u32) -> [u8; 16] {
    let mut info = [0u8; 16];
    info[0] = mode[5];
    info[4..12].copy_from_slice(&mode[8..16]);
    info[12..].copy_from_slice(&bytes.to_le_bytes());
    info
}

fn current(id: u32, owner: Identity) -> bool {
    (STATE.lock().requests.iter().flatten())
        .any(|r| r.id == id && r.owner == owner && r.visible && r.active)
}

/// Read sound without the grant lock: the driver asks the device, and in a
/// virtual machine its answer can take hundreds of milliseconds. The sound
/// goes only to a grant that is still there. `None` from `read` ends the grant.
/// Its buffer must not add up with those of `run` on the stack of the kernel.
#[inline(never)]
fn read_unlocked(
    state: Locked, id: u32, owner: Identity, to: u64, read: impl FnOnce(&mut [u8; 4096]) -> Option<usize>,
) -> Option<u32> {
    drop(state);
    let mut sound = Sound([0; 4096]);
    let buf = &mut sound.0;
    let Some(n) = read(buf) else {
        revoke_if_current(id);
        return None;
    };
    (n <= PAUSE || current(id, owner) && copy_to_user_bytes(to, &buf[..n], 4096)).then_some(n as u32)
}

fn revoke_if_current(id: u32) {
    let mut state = lock();
    let place = (state.requests.iter()).position(|r| r.as_ref().is_some_and(|r| r.id == id));
    if let Some(place) = place {
        state.revoke(place);
    }
}

/// Nobody can answer a question here, so the test enters the grant itself.
#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    const ID: u32 = u32::MAX;
    let owner = Identity { tid: scheduler::current_tid(), pd: 1 };
    let grant = || {
        let mut state = lock();
        state.requests[SCREEN] = Some(Request {
            owner, id: ID, asker: asker::Asker { name: Default::default(), place: Default::default() }, active: true, updated: 0, camera: None, visible: true,
            stream: None, microphone: None, recording: None,
        });
        state
    };
    let mut held = true;
    let n = read_unlocked(grant(), ID, owner, 0, |_| {
        held = STATE.is_held_by_cpu(crate::arch::hal::cpu_id() as u32);
        Some(0)
    });
    ctx.expect_true(!held, "the device is asked without the grant lock");
    ctx.expect_true(n == Some(0) && current(ID, owner), "silence keeps the grant");
    let n = read_unlocked(grant(), ID, owner, 0, |_| {
        revoke_if_current(ID);
        Some(4)
    });
    ctx.expect_true(n.is_none(), "no sound after the grant has gone meanwhile");
    let mut sound = core::mem::ManuallyDrop::new(Sound([0x55; 4096]));
    // SAFETY: dropped once, and its bytes stay in this frame.
    unsafe { core::mem::ManuallyDrop::drop(&mut sound) };
    // SAFETY: as above, the memory is initialized.
    let left = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(sound).cast::<[u8; 4096]>()) };
    ctx.expect_true(left.iter().all(|&b| b == 0), "and what was read is overwritten");
    let n = read_unlocked(grant(), ID, owner, 0, |_| None);
    ctx.expect_true(n.is_none() && !current(ID, owner), "a device that fails ends the grant");
    let mut all = Capture { session: 0, broker: None, next_id: 0, requests: [None, None, None, None], openers: [0; 8] };
    [5, 6, 5].into_iter().for_each(|tid| all.opens(tid));
    ctx.expect_true(all.openers.starts_with(&[5, 6, 0]), "a second program does not hide the first that opened a device");
    all.opener_ended(5);
    ctx.expect_true(!all.openers.contains(&5) && all.openers.contains(&6), "an ended one is forgotten, the other is not");
    (10..18).for_each(|tid| all.opens(tid));
    ctx.expect_true(all.openers == [10, 11, 12, 13, 14, 15, 16, 17], "the latest ones stay");
}
