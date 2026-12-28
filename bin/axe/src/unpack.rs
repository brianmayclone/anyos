//! Unpacks the Android that came with the system or an update. `lxed` starts
//! this once after the computer started, and again when an app waits for it.
//! Everything goes into a new folder, which then takes the place of the old one.
use anyos_std::{format, fs, posix, println, process, process::Thread, sys, String, Vec};
use core::ptr::addr_of_mut;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use libaxe::bundle::{self, List, Presence, State, HOME, LIST, PACKED, STATE, VERSION};
use libtls::crypto::sha256::sha256;
use libzip::{tar::TarEntry, xz::XzStream};

mod part;

const FRESH: &str = "/System/var/lxe/rootfs/opt/axe.new";
const OLD: &str = "/System/var/lxe/rootfs/opt/axe.old";
/// Its lock keeps a second start out.
const ONLY: &str = "/System/var/lxe/rootfs/opt/axe.lock";
/// Exists while an app waits.
pub const WANTED: &str = "/System/var/lxe/rootfs/opt/axe.wanted";

const STACK: usize = 1 << 20;
const DICTIONARY: usize = 16 << 20;
const BLOCK: usize = 512;
/// An archive, its dictionary and room for the system
const MEMORY_PER_WORKER: u64 = 192 << 20;
const WORKERS: usize = 4;
const LOW: u8 = 1;
const NORMAL: u8 = 100;

static mut JOB: Option<(&'static List<'static>, &'static str)> = None;
static NEXT: AtomicU32 = AtomicU32::new(0);
static ACTIVE: AtomicU32 = AtomicU32::new(0);
static FAILED: AtomicBool = AtomicBool::new(false);
static WRITTEN: AtomicU64 = AtomicU64::new(0);

fn exists(path: &str) -> bool {
    fs::lstat(path, &mut [0; 7]) == 0
}

/// Removes a folder. Links are removed, not followed.
fn remove(path: &str) -> bool {
    let mut info = [0u32; 7];
    if fs::lstat(path, &mut info) != 0 {
        return true;
    }
    if info[0] == 1 && info[2] & 1 == 0 {
        for entry in fs::read_dir(path).into_iter().flatten() {
            if !matches!(entry.name.as_str(), "." | "..") && !remove(&format!("{path}/{}", entry.name)) {
                return false;
            }
        }
    }
    fs::unlink(path) == 0
}

fn tell(state: State) {
    // A reader must never see half a line.
    let next = format!("{STATE}.new");
    if fs::write_bytes(&next, state.text().as_bytes()).is_ok() {
        fs::chmod(&next, posix::encode(0o644, false));
        fs::rename(&next, STATE);
    }
}

/// The folders above `path`, each made once per worker.
fn folders(path: &str, made: &mut Vec<String>) -> Option<()> {
    for (end, _) in path.match_indices('/') {
        let folder = &path[..end];
        if made.iter().rev().any(|m| m == folder) {
            continue;
        }
        let full = format!("{FRESH}/{folder}");
        // Another worker may be first.
        if !exists(&full) && fs::mkdir(&full) == 0 {
            fs::chmod(&full, posix::encode(0o755, true));
        }
        let mut info = [0u32; 7];
        if fs::lstat(&full, &mut info) != 0 || info[0] != 1 || info[2] & 1 != 0 {
            return None;
        }
        made.push(folder.into());
    }
    Some(())
}

/// One archive. Its links are made last, so that no file goes through a link.
fn archive(part: &bundle::Part) -> Option<Vec<(String, String)>> {
    use fs::Read;
    let path = format!("{PACKED}/{}", part.name);
    let packed = part::verified(
        part.name,
        part.packed,
        part.digest,
        |out, length| {
            let mut file = match fs::File::open(&path) {
                Ok(file) => file,
                Err(error) => {
                    println!("AXE_UNPACK_OPEN_ERROR {} {error:?}", part.name);
                    return false;
                }
            };
            let size = file.metadata().ok().map(|info| info[1]);
            if let Err(error) = part::bounded(out, length, |buf| file.read(buf)) {
                println!("AXE_UNPACK_READ_ERROR {} {error:?} size={size:?} offset={}", part.name, out.len());
                return false;
            }
            if out.len() as u64 != part.packed {
                println!("AXE_UNPACK_SIZE {} metadata={size:?} end={}", part.name, out.len());
            }
            true
        },
        sha256,
    )?;
    let mut stream = XzStream::new(&packed, DICTIONARY)?;
    let (mut links, mut made) = (Vec::new(), Vec::new());
    let (mut bytes, mut entries) = (0u64, 0);
    let mut header = [0; BLOCK];
    loop {
        stream.read_exact(&mut header)?;
        if header == [0; BLOCK] {
            break;
        }
        let entry = TarEntry::from_header(&header, 0)?;
        entries += 1;
        bytes = bytes.checked_add(entry.size)?;
        if !bundle::plain_path(&entry.name) || entries > part.entries || bytes > part.bytes {
            return None;
        }
        folders(&entry.name, &mut made)?;
        match entry.typeflag {
            b'2' if entry.size == 0 && bundle::inner_link(&entry.name, &entry.link_name) => {
                links.push((entry.name, entry.link_name));
                continue;
            }
            b'0' => {}
            _ => return None,
        }
        file(&entry, &mut stream)?;
        if exists(WANTED) {
            process::set_priority(0, NORMAL);
        }
        if FAILED.load(Acquire) {
            return None;
        }
    }
    (bytes == part.bytes && entries == part.entries).then_some(links)
}

fn file(entry: &TarEntry, stream: &mut XzStream) -> Option<()> {
    use fs::Write;
    let path = format!("{FRESH}/{}", entry.name);
    if exists(&path) {
        return None;
    }
    let mut out = fs::File::create(&path).ok()?;
    let mut left = entry.size as usize;
    while left != 0 {
        let chunk = stream.take(left.min(1 << 20))?;
        if chunk.is_empty() {
            return None;
        }
        let mut rest = chunk;
        while !rest.is_empty() {
            let n = out.write(rest).ok().filter(|n| *n != 0)?;
            rest = &rest[n..];
        }
        left -= chunk.len();
        WRITTEN.fetch_add(chunk.len() as u64, Relaxed);
    }
    drop(out);
    let bits = if entry.mode & 0o111 != 0 { 0o755 } else { 0o644 };
    if fs::chmod(&path, posix::encode(bits, false)) != 0 {
        return None;
    }
    stream.read_exact(&mut [0; BLOCK][..entry.size.next_multiple_of(BLOCK as u64) as usize - entry.size as usize])
}

static LINKS: AtomicBool = AtomicBool::new(false);
static mut FOUND: Vec<(String, String)> = Vec::new();

fn work() {
    process::set_priority(0, if exists(WANTED) { NORMAL } else { LOW });
    let list = unsafe { (*addr_of_mut!(JOB)).unwrap().0 };
    while let Some(part) = list.parts.get(NEXT.fetch_add(1, AcqRel) as usize) {
        if FAILED.load(Acquire) {
            break;
        }
        match archive(part) {
            Some(links) => {
                while LINKS.swap(true, Acquire) {
                    process::sleep(1);
                }
                unsafe { (*addr_of_mut!(FOUND)).extend(links) };
                LINKS.store(false, Release);
            }
            None => {
                println!("AXE_UNPACK_FAILED {}", part.name);
                FAILED.store(true, Release);
            }
        }
    }
    ACTIVE.fetch_sub(1, AcqRel);
}

fn workers() -> usize {
    let mut memory = [0; 32];
    sys::sysinfo(0, &mut memory);
    let free = u32::from_le_bytes(memory[4..8].try_into().unwrap()) as u64 * 4096;
    ((free / 2 / MEMORY_PER_WORKER) as usize).min(sys::cpu_count() as usize).clamp(1, WORKERS)
}

fn all(list: &'static List<'static>) -> bool {
    unsafe { *addr_of_mut!(JOB) = Some((list, FRESH)) };
    let count = workers();
    ACTIVE.store(count as u32, Release);
    let mut threads = Vec::new();
    for _ in 0..count {
        match Thread::spawn_with_stack(work, STACK, "axe-unpack") {
            Ok(thread) => threads.push(thread),
            Err(_) => _ = ACTIVE.fetch_sub(1, AcqRel),
        }
    }
    let mut shown = u32::MAX;
    while ACTIVE.load(Acquire) != 0 {
        let percent = (WRITTEN.load(Relaxed) * 99 / list.bytes().max(1)) as u32;
        if percent != shown {
            shown = percent;
            tell(State::Unpacking(percent));
        }
        process::sleep(100);
    }
    drop(threads);
    // Without a single thread nothing was done.
    if FAILED.load(Acquire) || NEXT.load(Acquire) < list.parts.len() as u32 {
        return false;
    }
    let links = unsafe { core::mem::take(&mut *addr_of_mut!(FOUND)) };
    links.iter().all(|(path, target)| {
        let ok = fs::symlink(target, &format!("{FRESH}/{path}")) == 0;
        if !ok {
            println!("AXE_UNPACK_LINK {}", path);
        }
        ok
    })
}

/// Leave the previous tree intact until all running apps have stopped.
fn wait_for_apps() -> bool {
    loop {
        // A failed snapshot gives no evidence that the old tree is idle.
        let Some(records) = sys::threads() else { return false };
        if !records.chunks_exact(sys::THREAD_RECORD).any(|r| {
            r[8..32].split(|c| *c == 0).next() == Some(b"enter")
        }) {
            return true;
        }
        tell(State::Waiting);
        process::sleep(1000);
    }
}

/// A version marker alone is insufficient after an interrupted update.
fn ready(folder: &str, manifest: &str) -> bool {
    let version = fs::read_to_string(&format!("{folder}/{VERSION}")).ok();
    bundle::presence(Some(manifest), version.as_deref(), bundle::has_launcher(folder)) == Presence::Ready
}

fn swap() -> bool {
    if exists(HOME) {
        if !wait_for_apps() {
            return false;
        }
        if !remove(OLD) || fs::rename(HOME, OLD) != 0 {
            return false;
        }
    }
    let done = fs::rename(FRESH, HOME) == 0;
    if !done && !exists(HOME) {
        fs::rename(OLD, HOME);
    }
    fs::sync();
    done
}

fn missing_room(list: &List, free: u64) -> u32 {
    (list.room().saturating_sub(free)).div_ceil(1 << 20) as u32
}

/// Only for the system. Returns the exit code.
pub fn run() -> u32 {
    if process::getuid() != 0 {
        println!("axe: only the system unpacks Android");
        return 1;
    }
    for (end, _) in HOME.match_indices('/').skip(1) {
        if !exists(&HOME[..end]) {
            fs::mkdir(&HOME[..end]);
            fs::chmod(&HOME[..end], posix::encode(0o755, true));
        }
    }
    if fs::write_bytes(ONLY, b"").is_err() {
        return 1;
    }
    // Whoever can open it can hold it.
    fs::chmod(ONLY, posix::encode(0o600, false));
    let Ok(_only) = fs::File::open_with(ONLY, fs::O_EXLOCK) else { return 0 };
    let result = unpack();
    if let Some(state) = result {
        println!("AXE_UNPACK {}", state.text());
        tell(state);
    } else {
        remove(STATE);
    }
    remove(WANTED);
    result.is_some() as u32
}

/// None when Android is ready or does not belong to this system.
fn unpack() -> Option<State> {
    // Read one manifest for both the version check and extraction. An I/O
    // failure must not look like a completed update or discard a staged tree.
    if fs::lstat_result(LIST, &mut [0; 7]) == Err(anyos_std::error::Error::NotFound) {
        return None;
    }
    let Ok(text) = fs::read_to_string(LIST) else { return Some(State::Failed) };
    let text: &'static str = String::leak(text);
    let Some(list) = bundle::parse(text, sha256) else { return Some(State::Failed) };
    if ready(HOME, text) {
        remove(FRESH);
        remove(OLD);
        return None;
    }
    let start = sys::uptime_ms();
    tell(State::Unpacking(0));
    let list: &'static List<'static> = anyos_std::Box::leak(anyos_std::Box::new(list));
    if !ready(FRESH, text) {
        if !remove(FRESH) {
            return Some(State::Failed);
        }
        // Keep the installed tree (or the only backup after a power cut)
        // until its replacement has been unpacked and checked.
        let Some(space) = fs::statfs("/") else { return Some(State::Failed) };
        let missing = missing_room(list, space.free_bytes);
        if missing != 0 {
            return Some(State::NoRoom(missing));
        }
        fs::mkdir(FRESH);
        fs::chmod(FRESH, posix::encode(0o755, true));
        if !all(list) || !bundle::has_launcher(FRESH) {
            remove(FRESH);
            return Some(State::Failed);
        }
        // The files have to be on the disk before the version says so.
        fs::sync();
        let head = &text[..text.find('\n').unwrap_or(0) + 1];
        if fs::write_bytes(&format!("{FRESH}/{VERSION}"), head.as_bytes()).is_err() {
            return Some(State::Failed);
        }
        fs::sync();
    }
    if !swap() {
        return Some(State::Failed);
    }
    println!("AXE_UNPACKED {} ms, {} MB", sys::uptime_ms().wrapping_sub(start), list.bytes() >> 20);
    remove(OLD);
    None
}
