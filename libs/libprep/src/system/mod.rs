//! The work on anyOS: load the installer and the drivers and put them together.
//! Runs on a thread of its own. Only one job at a time, because the network
//! library remembers one answer.
mod disk;
pub mod stick;
mod web;

use crate::{
    chips::Chip,
    drivers, iso,
    release::{self, checksum, Release},
    Net,
};
use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use anyos_std::{fs, sys};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use disk::{File, Image};
use stick::{Drive, Sticks};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Error {
    Network,
    /// The content differs from its checksum or makes no sense.
    Damaged,
    Disk,
    Full,
    /// Bytes that are missing
    Space(u64),
    /// The user or the system did not allow to write the stick.
    Denied,
    /// The stick was pulled out.
    Gone,
    /// Something on the stick is in use.
    Busy,
    /// Bytes that the stick needs
    Small(u64),
    /// The stick returned something else.
    Defective,
    Stopped,
}
pub type Result<T> = core::result::Result<T, Error>;

/// Set by the user interface to cancel
#[derive(Default)]
pub struct Stop(AtomicBool);
impl Stop {
    pub const fn new() -> Self {
        Self(AtomicBool::new(false))
    }
    pub fn set(&self, on: bool) {
        self.0.store(on, Relaxed);
    }
    pub fn check(&self) -> Result<()> {
        if self.0.load(Relaxed) { Err(Error::Stopped) } else { Ok(()) }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    Installer,
    Drivers,
    Building,
    Writing,
    Checking,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    File(String),
    Stick(Drive),
}
#[derive(Clone)]
pub struct Plan {
    /// Folder for downloads
    pub cache: String,
    pub release: Release,
    pub chips: Vec<&'static Chip>,
    pub target: Target,
    pub sticks: &'static dyn Sticks,
}
/// Packages that were added, and chips without one
#[derive(Debug, Default)]
pub struct Outcome {
    pub added: usize,
    pub missing: Vec<&'static str>,
}

/// Folder with one package per chip that the kernel looks through
const STORE: &str = "System/Drivers/nt";
/// Days before the catalog is asked again
const FRESH: u32 = 14;
const NOTE: &str = "package.txt";
/// Usual size of a package that is not there yet
const PACKAGE: u64 = 12 << 20;

/// Releases with an installer, the newest first. Without a network the last
/// answer serves; the second value tells whether the list is current.
pub fn releases(cache: &str, stop: &Stop) -> Result<(Vec<Release>, bool)> {
    let file = format!("{cache}/releases.json");
    let failed = match stop.text(release::RELEASES, None) {
        Ok(text) if !release::parse(&text).is_empty() => {
            if disk::folder(cache).is_ok() {
                let _ = fs::write_bytes(&file, text.as_bytes());
            }
            return Ok((release::parse(&text), true));
        }
        Ok(_) => Error::Network,
        Err(e) => e,
    };
    stop.check()?;
    let mut old = release::parse(&fs::read_to_string(&file).unwrap_or_default());
    if let Ok(new) = release::latest(stop) {
        if !old.iter().any(|r| r.tag == new.tag) {
            old.push(new);
            release::sort(&mut old);
        }
        return Ok((old, true));
    }
    if old.is_empty() { Err(failed) } else { Ok((old, false)) }
}

fn image(cache: &str, r: &Release, end: &str) -> String {
    format!("{cache}/iso/{}.{end}", r.tag)
}
/// Bytes of an installer that are already there
pub fn loaded(cache: &str, r: &Release) -> u64 {
    disk::size(&image(cache, r, "iso")).max(disk::size(&image(cache, r, "part"))).min(r.bytes)
}
pub fn forget(cache: &str, r: &Release) {
    for end in ["iso", "part", "sha256"] {
        fs::unlink(&image(cache, r, end));
    }
}
/// Load the installer unless it is there, and check it in any case.
fn installer(cache: &str, r: &Release, stop: &Stop, tell: &dyn Fn(f32)) -> Result<String> {
    disk::folder(&format!("{cache}/iso"))?;
    let (whole, part, list) = (image(cache, r, "iso"), image(cache, r, "part"), image(cache, r, "sha256"));
    let sums = match stop.text(&r.sums, None) {
        Ok(text) => {
            let _ = fs::write_bytes(&list, text.as_bytes());
            text
        }
        Err(e) => fs::read_to_string(&list).map_err(|_| e)?,
    };
    let sum = checksum(&sums).ok_or(Error::Damaged)?;
    for again in [false, true] {
        if !disk::exists(&whole) {
            web::file(&r.image, &part, r.bytes, stop, &mut |n, all| tell(0.9 * n as f32 / all as f32))?;
        }
        let there = if disk::exists(&whole) { &whole } else { &part };
        if disk::digest(there, stop, &mut |n, all| tell(0.9 + 0.1 * n as f32 / all.max(1) as f32))? == sum {
            if there == &part {
                disk::rename(&part, &whole)?;
            }
            return Ok(whole);
        }
        // Once more from the start
        fs::unlink(there);
        if again {
            break;
        }
    }
    Err(Error::Damaged)
}

/// Days on a scale that only serves to measure distances
fn today() -> u32 {
    let mut t = [0; 8];
    sys::time(&mut t);
    u32::from(u16::from_le_bytes([t[0], t[1]])) * 372 + u32::from(t[2]) * 31 + u32::from(t[3])
}
/// Names of a package kept from an earlier run, and whether the catalog need
/// not be asked. The signature is checked again.
fn kept(folder: &str, chip: &Chip) -> Option<(Vec<String>, bool)> {
    let note = fs::read_to_string(&format!("{folder}/{NOTE}")).ok()?;
    let mut lines = note.lines();
    let day: u32 = lines.next()?.parse().ok()?;
    let mut files = BTreeMap::new();
    for name in lines {
        files.insert(name.to_string(), disk::load(&format!("{folder}/{name}")).ok()?);
    }
    let found = drivers::pick(&files, chip)?;
    Some((found.files.into_keys().collect(), today().checked_sub(day).is_some_and(|d| d < FRESH)))
}
fn is_kept(cache: &str, chip: &Chip) -> bool {
    disk::exists(&format!("{cache}/drivers/{}/{NOTE}", chip.key))
}
fn keep(folder: &str, package: &drivers::Package, whole: bool) -> Result<()> {
    disk::folder(folder)?;
    let note = format!("{folder}/{NOTE}");
    // Without its note a half-written package does not count.
    fs::unlink(&note);
    let mut text = if whole { today() } else { 0 }.to_string();
    for (name, data) in &package.files {
        let mut file = File::create(&format!("{folder}/{name}"))?;
        file.write(data)?;
        file.finish()?;
        text += "\n";
        text += name;
    }
    fs::write_bytes(&note, text.as_bytes()).map_err(|_| Error::Disk)
}
/// Names of the files of a package, from the cache or from Microsoft
fn package(cache: &str, chip: &Chip, stop: &Stop, progress: &mut dyn FnMut(u64, u64)) -> Result<Option<Vec<String>>> {
    let folder = format!("{cache}/drivers/{}", chip.key);
    let old = kept(&folder, chip);
    if let Some((names, true)) = old {
        return Ok(Some(names));
    }
    match (drivers::fetch(stop, chip, progress), old) {
        (Err(Error::Stopped), _) => Err(Error::Stopped),
        // Without a network the older package still serves.
        (Err(_) | Ok((None, _)), Some((names, _))) => Ok(Some(names)),
        (Ok((Some(package), whole)), _) => {
            keep(&folder, &package, whole)?;
            Ok(Some(package.files.into_keys().collect()))
        }
        (Err(e), None) => Err(e),
        (Ok((None, _)), None) => Ok(None),
    }
}

/// How long the parts take, in megabytes of a download
struct Weights([f32; 5]);
impl Weights {
    fn of(plan: &Plan) -> Self {
        let size = plan.release.bytes as f32 / 1e6;
        let missing = plan.chips.iter().filter(|c| !is_kept(&plan.cache, c)).count();
        let load = size - loaded(&plan.cache, &plan.release) as f32 / 1e6 * 0.9;
        let drivers = missing as f32 * 30.0 + plan.chips.len() as f32;
        match plan.target {
            Target::File(_) => Self([load, drivers, size * 0.3, 0.0, 0.0]),
            Target::Stick(_) => Self([load, drivers, size * 0.3, size, size * 0.5]),
        }
    }
    fn at(&self, stage: Stage, part: f32) -> f32 {
        let n = stage as usize;
        let before: f32 = self.0[..n].iter().sum();
        (before + self.0[n] * part.clamp(0.0, 1.0)) / self.0.iter().sum::<f32>()
    }
}

fn room(path: &str, bytes: u64) -> Result<()> {
    match disk::space(path) {
        Some(free) if free < bytes => Err(Error::Space(bytes - free)),
        _ => Ok(()),
    }
}

/// Do everything. `tell` gets a value from 0 to 1.
pub fn run(plan: &Plan, stop: &Stop, tell: &dyn Fn(Stage, f32)) -> Result<Outcome> {
    let weights = Weights::of(plan);
    let at = |stage, part| tell(stage, weights.at(stage, part));
    at(Stage::Installer, 0.0);
    disk::folder(&plan.cache)?;
    let work = match &plan.target {
        Target::File(to) => format!("{to}.part"),
        Target::Stick(_) => format!("{}/stick.part", plan.cache),
    };
    // A place that cannot be written is better known before a long download.
    File::create(&work)?;
    fs::unlink(&work);
    let new = plan.chips.iter().filter(|c| !is_kept(&plan.cache, c)).count() as u64 * PACKAGE;
    let load = plan.release.bytes - loaded(&plan.cache, &plan.release) + new;
    room(&plan.cache, load)?;
    room(&work, plan.release.bytes + new)?;
    if let Target::Stick(drive) = &plan.target {
        stick::fits(plan.release.bytes, drive)?;
    }
    let from = installer(&plan.cache, &plan.release, stop, &|part| at(Stage::Installer, part))?;

    let mut done = Outcome::default();
    // Path in the image and file in the cache
    let mut files = BTreeMap::new();
    let all = plan.chips.len() as f32;
    for (n, chip) in plan.chips.iter().enumerate() {
        let step = |part: f32| at(Stage::Drivers, (n as f32 + part) / all);
        step(0.0);
        let mut most = 0f32;
        let found = package(&plan.cache, chip, stop, &mut |have, total| {
            // Several archives per chip: never step back.
            most = most.max(if total == 0 { 0.5 } else { 0.9 * have as f32 / total as f32 });
            step(most);
        })?;
        match found {
            Some(names) => {
                done.added += 1;
                files.extend(names.into_iter().map(|name| {
                    (format!("{STORE}/{}/{name}", chip.key), format!("{}/drivers/{}/{name}", plan.cache, chip.key))
                }));
            }
            None => done.missing.push(chip.name),
        }
    }
    let more: u64 = files.values().map(|f| disk::size(f) + 4096).sum();
    room(&work, plan.release.bytes + more)?;
    if let Target::Stick(drive) = &plan.target {
        stick::fits(plan.release.bytes + more, drive)?;
    }
    // The result appears under its name only when it is complete.
    let end = build(&from, &work, &files, stop, &|part| at(Stage::Building, part)).and_then(|()| match &plan.target {
        Target::File(to) => disk::rename(&work, to),
        Target::Stick(drive) => stick::put(plan.sticks, drive, &work, stop, &at),
    });
    let end = match end {
        Err(Error::Disk) if disk::space(&work).is_some_and(|free| free < 4 << 20) => Err(Error::Full),
        end => end,
    };
    if end.is_err() || matches!(plan.target, Target::Stick(_)) {
        fs::unlink(&work);
    }
    end.map(|()| done)
}
/// Copy the installer and add the packages.
fn build(from: &str, to: &str, files: &BTreeMap<String, String>, stop: &Stop, tell: &dyn Fn(f32)) -> Result<()> {
    let all = disk::size(from).max(1);
    let (mut source, mut out) = (File::open(from)?, File::create(to)?);
    let (mut b, mut done) = (vec![0; 1 << 20], 0);
    loop {
        stop.check()?;
        let n = source.read(&mut b)?;
        if n == 0 {
            break;
        }
        out.write(&b[..n])?;
        done += n as u64;
        tell(done as f32 / all as f32 * 0.9);
    }
    if done != all {
        return Err(Error::Disk);
    }
    out.finish()?;
    if !files.is_empty() {
        let mut image = Image { read: File::open(to)?, write: File::change(to)? };
        iso::add_each(&mut image, files.keys(), &mut |path| {
            stop.check()?;
            disk::load(&files[path])
        })?;
        image.write.finish()?;
    }
    tell(1.0);
    Ok(())
}
