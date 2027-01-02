//! The work after the last question, on its own thread
use crate::{
    drivers,
    graphics::{self, Ready, Wanted},
    net::{self, Error, Result, Stop},
    release::{Kept, Release},
    stick::{self, Drive, Order},
};
use libprep::{chips::Chip, iso};
use std::{
    collections::BTreeMap,
    fs, io,
    io::{BufRead, BufReader, Read},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
    time::Duration,
};

#[derive(Clone)]
pub enum Target {
    File(PathBuf),
    Stick(Drive),
}
pub struct Plan {
    pub cache: PathBuf,
    pub release: Release,
    pub chips: Vec<&'static Chip>,
    /// Drivers of graphics cards
    pub graphics: Vec<Wanted>,
    pub target: Target,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    Installer,
    Drivers,
    Building,
    /// The system asks for administrator rights
    Permission,
    Writing,
    Checking,
}
#[derive(Debug)]
pub enum Failure {
    Network,
    Download,
    /// Bytes that are missing, and where
    Space(u64, PathBuf),
    /// The disk became full on the way.
    Full,
    Disk(String),
    Denied,
    Gone,
    Busy,
    /// Bytes that the stick needs
    Small(u64),
    /// The stick returned something else.
    Stick,
    Stopped,
}
pub enum Event {
    At(Stage, f32),
    /// Packages that were added and chips without one
    Done(usize, Vec<String>),
    Failed(Failure),
}
impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        match e {
            Error::Network(_) => Self::Network,
            Error::Damaged => Self::Download,
            Error::Disk(e) if matches!(e.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded) => Self::Full,
            Error::Disk(e) => Self::Disk(e.to_string()),
            Error::Stopped => Self::Stopped,
        }
    }
}

/// Folder with one package per chip that the kernel looks through
const STORE: &str = "System/Drivers/nt";
/// Packages loaded at the same time
const LANES: usize = 4;

#[cfg(unix)]
pub fn space(at: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(at.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(path.as_ptr(), &mut s) } == 0).then(|| s.f_bavail as u64 * s.f_frsize as u64)
}
#[cfg(windows)]
pub fn space(at: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = at.as_os_str().encode_wide().chain([0]).collect();
    let mut n = 0;
    let done = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(path.as_ptr(), &mut n, std::ptr::null_mut(), std::ptr::null_mut())
    };
    (done != 0).then_some(n)
}
fn room(at: &Path, bytes: u64) -> std::result::Result<(), Failure> {
    match space(at) {
        Some(free) if free < bytes => Err(Failure::Space(bytes - free, at.into())),
        _ => Ok(()),
    }
}
#[cfg(unix)]
fn same_disk(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    matches!((fs::metadata(a), fs::metadata(b)), (Ok(a), Ok(b)) if a.dev() == b.dev())
}
#[cfg(windows)]
fn same_disk(a: &Path, b: &Path) -> bool {
    matches!((a.components().next(), b.components().next()), (Some(a), Some(b)) if a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
}
/// Usual size of a package that is not there yet
const PACKAGE: u64 = 12 << 20;
/// Look for enough space before anything is loaded. The size of new packages
/// is an estimate, so the result is measured again before it is written.
fn ready(plan: &Plan, folder: &Path) -> std::result::Result<(), Failure> {
    let missing = plan.chips.iter().filter(|c| !drivers::is_kept(&plan.cache.join("drivers"), c)).count() as u64 * PACKAGE;
    let grows = plan.graphics.iter().map(Wanted::grows).sum::<u64>();
    // The archive and its files are in the cache at the same time.
    let cached = plan.graphics.iter().map(|w| w.missing(&plan.cache) * 4).sum::<u64>();
    let load = if plan.release.kept(&plan.cache) { 0 } else { plan.release.bytes - plan.release.begun(&plan.cache) };
    let copy = match &plan.target {
        Target::Stick(d) => {
            fits(plan.release.bytes + grows, d)?;
            if plan.chips.is_empty() && plan.graphics.is_empty() { 0 } else { plan.release.bytes + missing + grows }
        }
        Target::File(_) => plan.release.bytes + missing + grows,
    };
    if same_disk(&plan.cache, folder) {
        return room(folder, load + missing + cached + copy);
    }
    room(&plan.cache, load + missing + cached)?;
    room(folder, copy)
}
fn fits(bytes: u64, drive: &Drive) -> std::result::Result<(), Failure> {
    if bytes.next_multiple_of(4096) > drive.bytes { Err(Failure::Small(bytes)) } else { Ok(()) }
}

/// Megabytes of graphics drivers to load
fn cards(plan: &Plan) -> f32 {
    plan.graphics.iter().map(|w| w.missing(&plan.cache) as f32 / 1e6 + 1.0).sum()
}
/// How long the parts take, in megabytes of a download
struct Weights([f32; 6]);
impl Weights {
    fn of(plan: &Plan) -> Self {
        let size = plan.release.bytes as f32 / 1e6;
        let load = if plan.release.kept(&plan.cache) { size * 0.1 } else { size - plan.release.begun(&plan.cache) as f32 / 1e6 * 0.9 };
        let missing = plan.chips.iter().filter(|c| !drivers::is_kept(&plan.cache.join("drivers"), c)).count();
        let stick = if matches!(plan.target, Target::Stick(_)) { size } else { 0.0 };
        Self([load, missing as f32 * 30.0 + plan.chips.len() as f32 + cards(plan), size * 0.15, 0.0, stick * 2.0, stick])
    }
    fn at(&self, stage: Stage, part: f32) -> f32 {
        let n = stage as usize;
        let before: f32 = self.0[..n].iter().sum();
        (before + self.0[n] * part.clamp(0.0, 1.0)) / self.0.iter().sum::<f32>()
    }
}

type Packages = (BTreeMap<String, Vec<u8>>, usize, Vec<String>);
fn collect(plan: &Plan, stop: &Stop, tell: &(dyn Fn(Stage, f32) + Sync)) -> Result<Packages> {
    let next = AtomicUsize::new(0);
    let state = Mutex::new((vec![0f32; plan.chips.len()], BTreeMap::new(), 0, Vec::new(), None));
    std::thread::scope(|s| {
        for _ in 0..LANES.min(plan.chips.len()) {
            s.spawn(|| loop {
                let n = next.fetch_add(1, Ordering::Relaxed);
                let Some(chip) = plan.chips.get(n) else { break };
                if state.lock().unwrap().4.is_some() {
                    break;
                }
                let step = |part: f32| {
                    let mut s = state.lock().unwrap();
                    // Several archives per chip: never step back.
                    s.0[n] = s.0[n].max(part);
                    tell(Stage::Drivers, s.0.iter().sum::<f32>() / s.0.len() as f32);
                };
                let found = drivers::get(&plan.cache.join("drivers"), chip, stop, &mut |done, all| {
                    step(if all == 0 { 0.5 } else { 0.9 * done as f32 / all as f32 })
                });
                {
                    let mut s = state.lock().unwrap();
                    match found {
                        Ok(Some(package)) => {
                            s.2 += 1;
                            s.1.extend(package.files.into_iter().map(|(name, b)| (format!("{STORE}/{}/{name}", chip.key), b)));
                        }
                        Ok(None) => s.3.push(chip.name.to_string()),
                        Err(e) => s.4 = Some(e),
                    }
                }
                step(1.0);
            });
        }
    });
    let (_, files, count, missing, failed) = state.into_inner().unwrap();
    failed.map_or(Ok((files, count, missing)), Err)
}

/// Copy the installer and add the packages.
fn build(from: &Path, to: &Path, files: &BTreeMap<String, Vec<u8>>, cards: &[Ready], stop: &Stop, tell: &dyn Fn(f32)) -> Result<()> {
    let disk = Error::Disk;
    let mut source = fs::File::open(from).map_err(disk)?;
    let all = source.metadata().map_err(disk)?.len().max(1);
    let mut out = fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(to).map_err(disk)?;
    let mut b = vec![0; 4 << 20];
    let mut done = 0;
    loop {
        stop.check()?;
        let n = source.read(&mut b).map_err(disk)?;
        if n == 0 {
            break;
        }
        io::Write::write_all(&mut out, &b[..n]).map_err(disk)?;
        done += n as u64;
        tell(done as f32 / all as f32 * 0.9);
    }
    if !files.is_empty() {
        iso::add(&mut net::Image(&mut out), files).map_err(disk)?;
    }
    // One file after another: a driver has gigabytes.
    for card in cards {
        let paths = card.paths();
        iso::add_each(&mut net::Image(&mut out), paths.iter(), &mut |p| {
            stop.check().map_err(|_| io::ErrorKind::Interrupted)?;
            card.load(p)
        })
        .map_err(|e| stop.check().err().unwrap_or(disk(e)))?;
    }
    out.sync_all().map_err(disk)?;
    tell(1.0);
    Ok(())
}

/// Start the part with administrator rights and follow it.
fn put(drive: &Drive, image: &Path, stop: &Stop, tell: &dyn Fn(Stage, f32)) -> std::result::Result<(), Failure> {
    let disk = |e: io::Error| Failure::from(Error::Disk(e));
    let bytes = fs::metadata(image).map_err(disk)?.len();
    fits(bytes, drive)?;
    tell(Stage::Permission, 0.0);
    let door = TcpListener::bind(("127.0.0.1", 0)).map_err(disk)?;
    door.set_nonblocking(true).map_err(disk)?;
    let mut secret = [0u8; 16];
    getrandom::getrandom(&mut secret).map_err(|e| Failure::Disk(e.to_string()))?;
    let token: String = secret.iter().map(|b| format!("{b:02x}")).collect();
    let image = image.to_str().ok_or_else(|| Failure::Disk("path".into()))?.to_string();
    let port = door.local_addr().map_err(disk)?.port();
    let order = Order { drive: drive.clone(), image, port, token: token.clone() };
    let mut child = stick::start_helper(&order).map_err(|_| Failure::Denied)?;
    let (mut ended, mut lines) = (0, None);
    while lines.is_none() {
        stop.check()?;
        if let Ok((line, _)) = door.accept() {
            line.set_nonblocking(false).map_err(disk)?;
            line.set_read_timeout(Some(Duration::from_secs(2))).map_err(disk)?;
            let mut reader = BufReader::new(line);
            let mut hello = String::new();
            if reader.read_line(&mut hello).is_ok() && hello.trim_end() == token {
                lines = Some(reader);
            }
            continue;
        }
        // Closed without a word: the user declined.
        if child.try_wait().map_err(disk)?.is_some() {
            ended += 1;
            if ended == 10 {
                return Err(Failure::Denied);
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    follow(lines.unwrap(), bytes, stop, tell)?;
    // Let it hand the drive back.
    for _ in 0..50 {
        if !matches!(child.try_wait(), Ok(None)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}
/// Listen to the part with administrator rights until it ends.
fn follow(mut lines: BufReader<TcpStream>, bytes: u64, stop: &Stop, tell: &dyn Fn(Stage, f32)) -> std::result::Result<(), Failure> {
    let disk = |e: io::Error| Failure::from(Error::Disk(e));
    lines.get_ref().set_read_timeout(Some(Duration::from_millis(500))).map_err(disk)?;
    let mut line = String::new();
    loop {
        // Closing the connection stops the other side.
        stop.check()?;
        match lines.read_line(&mut line) {
            Ok(0) => return Err(Failure::Gone),
            Ok(_) => {}
            // What arrived stays in `line`.
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => continue,
            Err(_) => return Err(Failure::Gone),
        }
        let (word, rest) = line.trim_end().split_once(' ').unwrap_or((line.trim_end(), ""));
        let part = || rest.parse::<u64>().unwrap_or(0) as f32 / bytes as f32;
        match word {
            "W" => tell(Stage::Writing, part()),
            "C" => tell(Stage::Checking, part()),
            "OK" => return Ok(()),
            _ => {
                return Err(match rest {
                    "damaged" => Failure::Stick,
                    "drive" => Failure::Gone,
                    "size" => Failure::Small(bytes),
                    "busy" => Failure::Busy,
                    other => Failure::Disk(other.into()),
                })
            }
        }
        line.clear();
    }
}

/// Do everything. `tell` gets a value that only grows, from 0 to 1.
pub fn run(plan: &Plan, stop: &Stop, tell: &(dyn Fn(Event) + Sync)) {
    let end = work(plan, stop, tell);
    tell(match end {
        Ok((n, missing)) => Event::Done(n, missing),
        Err(e) => Event::Failed(e),
    });
}
fn work(plan: &Plan, stop: &Stop, tell: &(dyn Fn(Event) + Sync)) -> std::result::Result<(usize, Vec<String>), Failure> {
    let weights = Weights::of(plan);
    let at = |stage, part| tell(Event::At(stage, weights.at(stage, part)));
    at(Stage::Installer, 0.0);
    fs::create_dir_all(&plan.cache).map_err(Error::Disk)?;
    // The result appears under its name only when it is complete.
    let (folder, work) = match &plan.target {
        Target::File(to) => {
            let mut name = to.file_name().unwrap_or_default().to_os_string();
            name.push(".part");
            (to.parent().unwrap_or(Path::new(".")).to_path_buf(), to.with_file_name(name))
        }
        Target::Stick(_) => (plan.cache.clone(), plan.cache.join("stick.part")),
    };
    // A place that cannot be written is better known before a long download.
    // This also clears what an earlier run left there.
    fs::create_dir_all(&folder).and_then(|_| fs::File::create(&work)).map_err(Error::Disk)?;
    let _ = fs::remove_file(&work);
    ready(plan, &folder)?;
    let installer = plan.release.get(&plan.cache, stop, &mut |load, check| at(Stage::Installer, load * 0.9 + check * 0.1))?;
    if !plan.chips.is_empty() || !plan.graphics.is_empty() {
        at(Stage::Drivers, 0.0);
    }
    // The part of the small packages in this stage
    let small = 1.0 - cards(plan) / weights.0[Stage::Drivers as usize].max(1.0);
    let (files, mut count, mut missing) = if plan.chips.is_empty() {
        Default::default()
    } else {
        collect(plan, stop, &|stage, part| at(stage, part * small))?
    };
    let mut ready = Vec::new();
    for (i, w) in plan.graphics.iter().enumerate() {
        let step = (1.0 - small) / plan.graphics.len() as f32;
        let found = graphics::first(&plan.cache, &w.card, &w.offers, stop, &mut |n, all| {
            at(Stage::Drivers, small + step * (i as f32 + n as f32 / all.max(1) as f32))
        })?;
        match found {
            Some(r) => ready.push(r),
            None => missing.push(w.name.clone()),
        }
    }
    count += ready.len();
    at(Stage::Building, 0.0);
    let need = plan.release.bytes + files.values().map(|b| b.len() as u64 + 4096).sum::<u64>() + ready.iter().map(Ready::bytes).sum::<u64>();
    if let Target::Stick(drive) = &plan.target {
        fits(need, drive)?;
    }
    let unchanged = files.is_empty() && ready.is_empty() && matches!(plan.target, Target::Stick(_));
    let end = (|| {
        if !unchanged {
            room(&folder, need)?;
            build(&installer, &work, &files, &ready, stop, &|part| at(Stage::Building, part))?;
        }
        match &plan.target {
            Target::File(to) => Ok(fs::rename(&work, to).map_err(Error::Disk)?),
            Target::Stick(drive) => put(drive, if unchanged { &installer } else { &work }, stop, &at),
        }
    })();
    if end.is_err() || matches!(plan.target, Target::Stick(_)) {
        let _ = fs::remove_file(&work);
    }
    end.map(|()| (count, missing))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stick::fake::Fault;
    /// A plan with an installer that is already there
    fn plan(name: &str, target: impl Fn(&Path) -> Target, bytes: u64) -> Plan {
        let cache = std::env::temp_dir().join(format!("anyos-prep-{}-{name}", std::process::id()));
        fs::create_dir_all(cache.join("iso")).unwrap();
        let nowhere = "http://127.0.0.1:9/".to_string();
        let release = Release { tag: "v1".into(), version: "1".into(), date: String::new(), preview: false, bytes, image: nowhere.clone(), sums: nowhere };
        Plan { target: target(&cache), cache, release, chips: Vec::new(), graphics: Vec::new() }
    }
    fn end(plan: &Plan) -> std::result::Result<(usize, Vec<String>), Failure> {
        let result = work(plan, &Stop::default(), &|_| {});
        fs::remove_dir_all(&plan.cache).unwrap();
        result
    }
    #[test]
    fn says_first_that_a_stick_is_too_small() {
        let stick = |_: &Path| Target::Stick(Drive { id: "none".into(), name: "none".into(), bytes: 1 << 20 });
        assert!(matches!(end(&plan("small", stick, 5 << 20)), Err(Failure::Small(n)) if n == 5 << 20));
    }
    #[test]
    fn says_first_that_space_is_missing() {
        let p = plan("space", |c| Target::File(c.join("a.iso")), 1 << 60);
        let cache = p.cache.clone();
        // Installer and result are on one disk: both count.
        assert!(matches!(end(&p), Err(Failure::Space(n, at)) if at == cache && n > 1 << 60));
    }
    #[test]
    fn says_first_that_a_place_cannot_be_written() {
        let p = plan("place", |c| Target::File(c.join("file/a.iso")), 1);
        fs::write(p.cache.join("file"), "x").unwrap();
        assert!(matches!(end(&p), Err(Failure::Disk(_))));
    }
    #[test]
    #[cfg(target_os = "linux")]
    fn knows_a_full_disk() {
        let e = fs::write("/dev/full", "x").unwrap_err();
        assert!(matches!(Failure::from(Error::Disk(e)), Failure::Full));
    }
    /// From the writing part over the connection to the failure in the window
    fn stick(fault: Fault, drive: u64) -> (std::result::Result<(), Failure>, Vec<u8>, Vec<u8>) {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("anyos-prep-stick-{}-{n}", std::process::id()));
        let image: Vec<u8> = (0..stick::CHUNK * 3 + 2048).map(|i| (i * 31 >> 3) as u8 | 1).collect();
        fs::write(&path, &image).unwrap();
        let door = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let drive = Drive { id: "test".into(), name: "Test".into(), bytes: drive };
        let order = Order { drive, image: path.to_str().unwrap().into(), port: door.local_addr().unwrap().port(), token: "t".into() };
        let writer = std::thread::spawn(move || stick::fake::helper(&order, fault));
        let mut lines = BufReader::new(door.accept().unwrap().0);
        lines.read_line(&mut String::new()).unwrap();
        let end = follow(lines, image.len() as u64, &Stop::default(), &|_, _| {});
        let left = writer.join().unwrap();
        fs::remove_file(&path).unwrap();
        (end, left, image)
    }
    const ROOM: u64 = stick::CHUNK as u64 * 4;
    /// Nothing on it that a computer would start
    fn no_start(left: &[u8]) -> bool {
        left[..stick::CHUNK].iter().all(|b| *b == 0)
    }
    #[test]
    fn a_good_stick_has_the_image() {
        let (end, left, image) = stick(Fault::None, ROOM);
        assert!(end.is_ok() && left[..image.len()] == image[..]);
    }
    #[test]
    fn a_stick_pulled_out_while_writing_is_gone() {
        // At the start, between blocks, and just before the last one
        for n in [0, stick::CHUNK as u64 + 5, stick::CHUNK as u64 * 3 + 5] {
            let (end, left, _) = stick(Fault::PulledWriting(n), ROOM);
            assert!(matches!(end, Err(Failure::Gone)), "{n}: {end:?}");
            assert!(n == 0 || no_start(&left));
        }
    }
    #[test]
    fn a_stick_pulled_out_while_checking_is_gone() {
        assert!(matches!(stick(Fault::PulledReading(stick::CHUNK as u64 + 5), ROOM).0, Err(Failure::Gone)));
    }
    #[test]
    fn a_stick_pulled_out_before_is_gone() {
        assert!(matches!(stick(Fault::Missing, ROOM).0, Err(Failure::Gone)));
    }
    #[test]
    fn a_stick_that_returns_something_else_is_defective() {
        assert!(matches!(stick(Fault::Forgets, ROOM).0, Err(Failure::Stick)));
    }
    #[test]
    fn a_broken_stick_keeps_the_error_of_the_system() {
        let (end, left, _) = stick(Fault::Broken(stick::CHUNK as u64 * 2), ROOM);
        assert!(matches!(end, Err(Failure::Disk(e)) if e.contains("input/output error [write ")));
        assert!(no_start(&left));
    }
    #[test]
    fn a_stick_in_use_is_busy() {
        assert!(matches!(stick(Fault::Busy, ROOM).0, Err(Failure::Busy)));
    }
    #[test]
    fn a_stick_that_became_smaller_stays_untouched() {
        let (end, left, image) = stick(Fault::None, stick::CHUNK as u64);
        assert!(matches!(end, Err(Failure::Small(n)) if n == image.len() as u64));
        assert!(left.is_empty());
    }
}
