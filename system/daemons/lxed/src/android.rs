//! Android is unpacked into the tree of Linux by `axe unpack`, a program that
//! holds the lock of a file meanwhile. Setting up, repairing and deleting the
//! whole environment takes the same lock. The service starts that program,
//! because it has the rights of the system.
use alloc::format;
use anyos_std::{error::Error, fs, posix, process, sys};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use libaxe::bundle::{self, Presence, State};

const PROGRAM: &str = "/System/bin/axe";
const FOLDER: &str = "/System/var/lxe/rootfs/opt";
/// Exists while an app waits, `axe` then hurries.
const WANTED: &str = "/System/var/lxe/rootfs/opt/axe.wanted";
/// Everybody can ask, so an attempt that failed is not repeated at once.
const PAUSE_MS: u32 = 15_000;

/// The running attempt, 0 for none
static UNPACKING: AtomicU32 = AtomicU32::new(0);
static STARTED: AtomicU32 = AtomicU32::new(0);
/// A request that came while the whole environment changed
static LATER: AtomicBool = AtomicBool::new(false);

pub(crate) fn unpacking() -> bool {
    let tid = UNPACKING.load(Relaxed);
    if tid != 0 && process::try_waitpid(tid) != process::STILL_RUNNING {
        UNPACKING.store(0, Relaxed);
    }
    UNPACKING.load(Relaxed) != 0
}

/// Without Linux the folder does not exist yet.
fn folder() {
    let mut info = [0; 7];
    for (end, _) in FOLDER.match_indices('/').skip(3).chain([(FOLDER.len(), "")]) {
        if fs::lstat(&FOLDER[..end], &mut info) != 0 && fs::mkdir(&FOLDER[..end]) == 0 {
            fs::chmod(&FOLDER[..end], posix::encode(0o755, true));
        }
    }
}

/// A separate unpacker may own the progress file even when the service
/// has no child. Release its lock before spawning the next unpacker.
fn clear_previous_error() {
    let Ok(Some(_guard)) = lock_folder(FOLDER) else { return };
    let Ok(text) = fs::read_to_string(bundle::STATE) else { return };
    if matches!(State::parse(&text), Some(State::NoRoom(_) | State::Failed)) {
        let _ = fs::unlink(bundle::STATE);
    }
}

/// After the start of the computer. Without anything to unpack, `axe` only
/// clears what an interrupted attempt left.
pub(crate) fn start() {
    if bundle::installed() == Presence::Missing || unpacking() {
        return;
    }
    folder();
    clear_previous_error();
    STARTED.store(sys::uptime_ms().max(1), Relaxed);
    match process::spawn(PROGRAM, "axe unpack") {
        0 | u32::MAX => {
            if let Ok(Some(_guard)) = lock_folder(FOLDER) {
                let _ = fs::write_bytes(bundle::STATE, State::Failed.text().as_bytes());
            }
        }
        tid => UNPACKING.store(tid, Relaxed),
    }
}

/// An app waits for Android.
pub(crate) fn wanted(changing: bool) {
    if bundle::installed() != Presence::Packed {
        return;
    }
    // A writer may be replacing the entire root. Do not recreate its
    // folders or publish a request in the old tree. tick() retries it.
    if changing {
        LATER.store(true, Relaxed);
        return;
    }
    folder();
    let _ = fs::write_bytes(WANTED, b"");
    if unpacking() {
        return;
    }
    if resting() {
        // The app checks STATE before the retry delay expires. A previous
        // failure does not describe the request that tick() will start.
        clear_previous_error();
        LATER.store(true, Relaxed);
    } else {
        start();
    }
}

/// The last attempt began a moment ago.
fn resting() -> bool {
    let started = STARTED.load(Relaxed);
    started != 0 && sys::uptime_ms().wrapping_sub(started) <= PAUSE_MS
}

pub(crate) fn tick(changing: bool) {
    // Also takes leave of an attempt that has ended
    let busy = unpacking();
    if !changing && !busy && !resting() && LATER.swap(false, Relaxed) {
        wanted(false);
    }
}

/// While this exists, `axe unpack` does not start.
pub(crate) struct Lock {
    _file: fs::File,
}

/// `Ok(None)` if this system has no Android to unpack, `Err` while that runs.
pub(crate) fn lock(rootfs: &str) -> Result<Option<Lock>, ()> {
    if fs::lstat(bundle::LIST, &mut [0; 7]) != 0 {
        return Ok(None);
    }
    lock_folder(&format!("{rootfs}/opt"))
}

fn lock_folder(folder: &str) -> Result<Option<Lock>, ()> {
    let exists = |path: &str| fs::lstat(path, &mut [0; 7]) == 0;
    if !exists(folder) && fs::mkdir(folder) == 0 {
        let _ = fs::chmod(folder, posix::encode(0o755, true));
    }
    let path = format!("{folder}/axe.lock");
    if !exists(&path) && fs::write_bytes(&path, b"").is_err() {
        // Nobody else can take the lock either.
        return Ok(None);
    }
    // Whoever can open it can hold it.
    let _ = fs::chmod(&path, posix::encode(0o600, false));
    match fs::File::open_with(&path, fs::O_EXLOCK) {
        Ok(file) => Ok(Some(Lock { _file: file })),
        // A damaged file must not keep anybody from repairing Linux.
        Err(e) if !matches!(e, Error::WouldBlock) => {
            anyos_std::println!("lxed: {path} cannot be locked: {e:?}");
            Ok(None)
        }
        Err(_) => {
            // Somebody waits now, so it may use the whole computer.
            let _ = fs::write_bytes(&format!("{folder}/axe.wanted"), b"");
            Err(())
        }
    }
}
