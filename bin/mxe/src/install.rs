//! Applications from disk images, installer packages and archives.
//!
//! Of a package its applications and shared files are taken, see `shared`. Its
//! scripts would run with the rights of the system, so they never run.
//!
//! A bundle keeps its macOS layout below `/Applications/NAME.app`. Beside
//! `Contents` it gets the three files that anyOS expects of an application:
//! `Info.conf`, `Icon.ico` and `Launch`. It is prepared in a hidden folder
//! and appears under its name only when it is complete.
use crate::{private, shared, unpacked};
use alloc::rc::Rc;
use anyos_std::{authorization::Action, format, fs, println, process, Box, String, Vec};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use libdmg::{archive, pkg::{self, Inside, Scratch}, udif, xar::Archive, Error, Kind, Source, Volume};
use libmxecore::{signature::{self, Signature}, shared::Shared, App, Entry};

const APPLICATIONS: &str = "/Applications";
const MARK: &str = "mxe_exec=";
/// Shared by the copying thread and its window.
pub struct Progress {
    done: AtomicU64,
    total: AtomicU64,
    stop: AtomicBool,
    /// Hears the percentage while files are copied.
    report: Option<fn(u32)>,
}

impl Progress {
    pub const fn new() -> Self {
        Progress { done: AtomicU64::new(0), total: AtomicU64::new(0), stop: AtomicBool::new(false), report: None }
    }
    pub const fn reporting(report: fn(u32)) -> Self {
        Progress { report: Some(report), ..Self::new() }
    }
    pub fn begin(&self, total: u64) {
        self.done.store(0, Relaxed);
        self.total.store(total, Relaxed);
    }
    pub fn cancel(&self) {
        self.stop.store(true, Relaxed);
    }
    pub fn percent(&self) -> u32 {
        (self.done.load(Relaxed) * 100 / self.total.load(Relaxed).max(1)).min(100) as u32
    }
    fn step(&self, bytes: u64) -> Result<()> {
        self.done.fetch_add(bytes, Relaxed);
        if let Some(report) = self.report {
            report(self.percent());
        }
        self.check()
    }
    pub fn check(&self) -> Result<()> {
        if self.stop.load(Relaxed) { Err("the installation was cancelled".into()) } else { Ok(()) }
    }
}

pub type Result<T> = core::result::Result<T, String>;

/// Closed with its last user.
struct Handle(u32);

impl Drop for Handle {
    fn drop(&mut self) {
        fs::close(self.0);
    }
}

/// An open file. Whoever has checked it goes on with a clone, never with the
/// path: there could be a different file by then.
#[derive(Clone)]
pub struct Image {
    file: Rc<Handle>,
    len: u64,
}

impl Image {
    pub fn open(path: &str) -> Result<Image> {
        let fd = fs::open(path, 0);
        if fd == u32::MAX {
            return Err(format!("{}: cannot open the file", path));
        }
        let len = fs::lseek64(fd, 0, fs::SEEK_END).unwrap_or(0);
        Ok(Image { file: Rc::new(Handle(fd)), len })
    }
}

impl Source for Image {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, at: u64, buf: &mut [u8]) -> libdmg::Result<()> {
        if at.checked_add(buf.len() as u64).is_none_or(|end| end > self.len) {
            return Err(Error::Truncated);
        }
        if fs::lseek64(self.file.0, at as i64, fs::SEEK_SET) != Some(at) {
            return Err(Error::Io);
        }
        let mut done = 0;
        while done < buf.len() {
            match fs::read(self.file.0, &mut buf[done..]) {
                0 | u32::MAX => return Err(Error::Io),
                n => done += n as usize,
            }
        }
        Ok(())
    }
}

fn text(error: Error) -> String {
    format!("{}", error)
}

fn exists(path: &str) -> bool {
    fs::lstat(path, &mut [0; 7]) == 0
}

/// Unpacked files of a package, deleted at the end.
struct Unpacked {
    file: Image,
    path: String,
}

impl Unpacked {
    fn new() -> Result<Unpacked> {
        // Not in `/tmp`, where others could change it after the check.
        let path = format!("{}/package-{}", private::work(&crate::home()?)?, process::getpid());
        let fd = fs::open(&path, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
        if fd == u32::MAX {
            return Err("cannot create a temporary file".into());
        }
        Ok(Unpacked { file: Image { file: Rc::new(Handle(fd)), len: 0 }, path })
    }
}

impl Drop for Unpacked {
    fn drop(&mut self) {
        fs::unlink(&self.path);
    }
}

impl Source for Unpacked {
    fn len(&self) -> u64 {
        self.file.len
    }
    fn read_at(&self, at: u64, buf: &mut [u8]) -> libdmg::Result<()> {
        self.file.read_at(at, buf)
    }
}

impl Scratch for Unpacked {
    fn append(&mut self, mut data: &[u8]) -> libdmg::Result<()> {
        if fs::lseek64(self.file.file.0, self.file.len as i64, fs::SEEK_SET) != Some(self.file.len) {
            return Err(Error::Io);
        }
        while !data.is_empty() {
            match fs::write(self.file.file.0, data) {
                0 | u32::MAX => return Err(Error::Unsupported("a package that needs more free space")),
                n => {
                    data = &data[n as usize..];
                    self.file.len += n as u64;
                }
            }
        }
        Ok(())
    }
}

/// What a package holds besides its applications and shared files. None of it is installed.
#[derive(Clone, Default)]
pub struct Rest {
    package: Option<Signature>,
    pub scripts: bool,
    pub files: usize,
}

pub struct Loaded {
    pub volume: Volume,
    pub apps: Vec<(App, Signature)>,
    pub shared: Vec<Shared>,
    pub rest: Rest,
}

impl Loaded {
    /// Bytes to copy.
    pub fn size(&self) -> u64 {
        self.apps.iter().map(|(app, _)| app.size).sum::<u64>() + self.shared.iter().map(|s| s.size).sum::<u64>()
    }
}

type Contents = (Volume, Vec<usize>, Vec<Shared>, Rest);

fn package(source: Box<dyn Source>, progress: &Progress) -> Result<Contents> {
    let archive = Archive::open(source).map_err(text)?;
    let signer = signature::package(&archive);
    if let Signature::Damaged(why) = signer {
        return Err(format!("the signature of the package is not valid: {}", why));
    }
    let package = pkg::open(&archive, Unpacked::new()?, &mut |_| progress.check().map_err(|_| Error::Io)).map_err(text)?;
    let (apps, files) = libmxecore::apps_in_package(&package.volume);
    if apps.is_empty() {
        return Err("the package contains no application, only files for the system".into());
    }
    let shared = libmxecore::shared::files(&package.volume).map_err(text)?;
    let files = files.saturating_sub(shared.iter().filter(|s| !s.folder).count());
    Ok((package.volume, apps, shared, Rest { package: Some(signer), scripts: package.scripts, files }))
}

/// Finds the applications of an image or package.
fn contents(file: Image, progress: &Progress) -> Result<Contents> {
    if Archive::is(&file) {
        return package(Box::new(file), progress);
    }
    if archive::is(&file) {
        let volume = archive::open(&file, Unpacked::new()?, &mut |_| progress.check().map_err(|_| Error::Io)).map_err(text)?;
        let apps = libmxecore::apps(&volume);
        return if apps.is_empty() { Err("the archive contains no application".into()) } else { Ok((volume, apps, Vec::new(), Rest::default())) };
    }
    if let udif::Opened::Image(image) = udif::Image::open(Box::new(file.clone())).map_err(text)? {
        image.verify().map_err(text)?;
    }
    let volume = libdmg::open(Box::new(file)).map_err(text)?;
    let apps = libmxecore::apps(&volume);
    if !apps.is_empty() {
        return Ok((volume, apps, Vec::new(), Rest::default()));
    }
    match libmxecore::packages(&volume)[..] {
        [] => Err("the image contains no application".into()),
        [node] if volume.nodes[node].kind == Kind::File => package(Box::new(Inside { volume, node }), progress),
        [_] => Err("the image contains an installer package of an old kind, which anyOS does not support".into()),
        _ => Err("the image contains several installer packages".into()),
    }
}

/// Checks the image before anything of it is used.
pub fn load(path: &str, progress: &Progress) -> Result<Loaded> {
    if unpacked::is(path) {
        let volume = unpacked::open(path, progress)?;
        let apps = libmxecore::apps(&volume);
        return inspect((volume, apps, Vec::new(), Rest::default()), progress);
    }
    load_open(Image::open(path)?, progress)
}

/// The same for a file that is open already.
pub fn load_open(file: Image, progress: &Progress) -> Result<Loaded> {
    inspect(contents(file, progress)?, progress)
}

fn inspect((volume, nodes, shared, mut rest): Contents, progress: &Progress) -> Result<Loaded> {
    let mut apps = Vec::new();
    for node in nodes {
        let named = |e| format!("{}: {}", volume.nodes[node].name, e);
        let inspect = if rest.package.is_some() { libmxecore::inspect_package } else { libmxecore::inspect };
        let app = inspect(&volume, node).map_err(named)?;
        let read = |n: usize, at: u64, buf: &mut [u8]| {
            progress.check().map_err(|_| Error::Io)?;
            volume.read(n, at, buf)
        };
        let signature = signature::check(&volume, node, &read).map_err(named)?;
        if let Signature::Damaged(why) = signature {
            return Err(format!("the signature of {} is not valid: {}", app.name, why));
        }
        // The bundle signature does not cover a separate package component.
        let signature = if app.uses_package_frameworks() && rest.package.as_ref() != Some(&signature) {
            Signature::Unknown("the app and its framework package have no matching signature")
        } else {
            signature
        };
        apps.push((app, signature));
    }
    rest.files = rest.files.saturating_sub(libmxecore::framework_files(&volume, apps.iter().map(|(app, _)| app)));
    Ok(Loaded { volume, apps, shared, rest })
}

pub fn signer(signature: &Signature) -> String {
    match signature {
        Signature::Developer { name, team } => format!("{} ({})", name, team),
        Signature::Anonymous => "Valid, but the developer is not known".into(),
        Signature::None => "Not signed".into(),
        Signature::Unknown(_) | Signature::Damaged(_) => "Could not be checked".into(),
    }
}

pub fn made_for(app: &App) -> &'static str {
    match (app.intel, app.arm) {
        (true, true) => "Intel and Apple Silicon",
        (true, false) => "Intel",
        (false, true) if translator() => "Apple Silicon",
        (false, true) => "Apple Silicon only, cannot run on this system",
        _ => "an unknown processor, cannot run",
    }
}

fn describe((app, signature): &(App, Signature)) {
    println!("{} {}", app.name, app.version);
    println!("  Identifier: {}", app.id);
    println!("  Made for:   {}", made_for(app));
    println!("  Signed by:  {}", signer(signature));
    println!("  Size:       {} MB in {} files", app.size.div_ceil(1_000_000), app.files);
}

impl Loaded {
    fn describe(&self) {
        self.apps.iter().for_each(describe);
        let shared = self.shared.iter().filter(|s| !s.folder).count();
        if shared != 0 {
            println!("  Shared:     {} files in /{}", shared, libmxecore::shared::FOLDER);
        }
        if self.rest.files != 0 {
            println!("  Left out:   {} files outside of the application", self.rest.files);
        }
        if self.rest.scripts {
            println!("  Not run:    scripts of the package, some functions may be missing");
        }
    }
}

pub fn info(image: &str) -> Result<()> {
    let found = load(image, &Progress::new())?;
    found.describe();
    Ok(())
}

/// Whether this system has what programs for Apple processors need.
fn translator() -> bool {
    fs::stat("/System/mxe/root-arm64", &mut [0u32; 7]) == 0
}

/// The first program that has no code for this system, as a message.
pub fn unsuitable(apps: &[(App, Signature)]) -> Option<String> {
    let arm = translator();
    let (app, _) = apps.iter().find(|(a, _)| !a.intel && !(a.arm && arm))?;
    Some(format!("{} has no version for the processor of this computer", app.name))
}

pub fn install(image: &str) -> Result<()> {
    let progress = Progress::new();
    let found = load(image, &progress)?;
    found.describe();
    for path in install_all(found, &progress, |_, _| Ok(()))? {
        println!("Installed {}", path);
    }
    Ok(())
}

/// Returns the new bundles.
pub fn install_all(mut found: Loaded, progress: &Progress,
                   confirm: impl FnOnce(&Loaded, bool) -> Result<()>) -> Result<Vec<String>> {
    if let Some(message) = unsuitable(&found.apps) {
        return Err(message);
    }
    // Resolve every destination before confirmation or writing shared files.
    // The chosen name also counts toward the path limit in libmxecore::plan.
    let mut targets: Vec<(String, bool)> = Vec::new();
    for (app, _) in &mut found.apps {
        let (name, replace) = destination(app)?;
        let path = format!("{APPLICATIONS}/{name}.app");
        let key = path.to_lowercase();
        if targets.iter().any(|(other, _)| other.to_lowercase() == key) {
            return Err(format!("the package contains two applications for {path}"));
        }
        app.name = name;
        targets.push((path, replace));
    }
    confirm(&found, targets.iter().any(|(_, replace)| *replace))?;
    // Every file also needs a cluster and a directory entry.
    let files = found.apps.iter().map(|(app, _)| app.files).sum::<usize>() + found.shared.len();
    if found.size() + files as u64 * 8192 > fs::statfs(APPLICATIONS).map_or(u64::MAX, |s| s.free_bytes) {
        return Err("not enough free space".into());
    }
    let _approval = Action::Applications.request().map_err(String::from)?;
    for ((app, _), (path, replace)) in found.apps.iter().zip(&targets) {
        check_target(path, &app.id, *replace)?;
    }
    shared::install(&found.volume, &found.shared, progress)?;
    let paths = found.apps.iter().zip(targets).map(|((app, _), (path, replace))| {
        install_app(&found.volume, app, path, replace, progress)
    }).collect();
    fs::sync();
    paths
}

#[derive(PartialEq)]
enum Slot {
    Free,
    Matching,
    Occupied,
}

// A launcher from another platform, a link, or an unreadable bundle is
// never a replacement candidate, even when its display name matches.
fn slot(path: &str, id: &str) -> Slot {
    let mut stat = [0; 7];
    match fs::lstat_result(path, &mut stat) {
        Err(anyos_std::error::Error::NotFound) => return Slot::Free,
        Ok(_) if stat[0] == 1 && stat[2] & 1 == 0 => {}
        _ => return Slot::Occupied,
    }
    let file = format!("{path}/Info.conf");
    if fs::lstat(&file, &mut stat) == 0 && stat[0] == 0 && stat[2] & 1 == 0 {
        if let Ok(info) = fs::read_to_string(&file) {
            let saved = info.lines().find_map(|line| line.strip_prefix("mxe_id="));
            if !id.is_empty() && saved == Some(id) && info.lines().any(|line| line.starts_with(MARK)) {
                return Slot::Matching;
            }
        }
    }
    Slot::Occupied
}

/// Look for an update before choosing a free name. Removing the other
/// launcher must not cause the next update to create a second Mac copy.
fn destination(app: &App) -> Result<(String, bool)> {
    if app.name.is_empty() || app.name.starts_with('.') {
        return Err("the application has no usable name".into());
    }
    let mut free = None;
    for name in [app.name.clone(), format!("{} (Mac)", app.name)] {
        match slot(&format!("{APPLICATIONS}/{name}.app"), &app.id) {
            Slot::Matching => return Ok((name, true)),
            Slot::Free if app.id.is_empty() => return Ok((name, false)),
            Slot::Occupied if app.id.is_empty() => {
                return Err(format!("{name} is already in use and the new app has no bundle identifier"));
            }
            Slot::Free if free.is_none() => free = Some(name),
            _ => {}
        }
    }
    free.map(|name| (name, false)).ok_or_else(|| format!("{} and {} (Mac) are already in use", app.name, app.name))
}

fn check_target(path: &str, id: &str, replace: bool) -> Result<()> {
    let expected = if replace { Slot::Matching } else { Slot::Free };
    if slot(path, id) != expected {
        return Err(format!("{path} changed during installation"));
    }
    Ok(())
}

fn install_app(volume: &Volume, app: &App, path: String, replace: bool, progress: &Progress) -> Result<String> {
    let plan = libmxecore::plan(volume, app).map_err(|e| format!("{}: {}", app.name, e))?;
    let stage = format!("{}/.mxe-{}", APPLICATIONS, process::getpid());
    let old = format!("{}-old", stage);
    if exists(&stage) || fs::mkdir(&stage) != 0 {
        return Err(format!("no permission to write to {}", APPLICATIONS));
    }
    let result = fill(volume, app, &plan, &stage, progress).and_then(|()| {
        check_target(&path, &app.id, replace)?;
        if replace && fs::rename_new(&path, &old).is_err() {
            return Err(format!("cannot replace {}", path));
        }
        if fs::rename_new(&stage, &path).is_err() {
            if replace && fs::rename_new(&old, &path).is_err() {
                return Err(format!("cannot restore {path}, the previous application is in {old}"));
            }
            return Err(format!("cannot create {}", path));
        }
        Ok(())
    });
    if result.is_err() {
        remove(&stage);
    } else if replace && !remove(&old) {
        println!("mxe: could not remove all files of the previous version in {}", old);
    }
    result.map(|()| {
        // The documents that it opens. Without this they count from the next start on.
        libopen::registry::refresh(&path);
        path
    })
}

/// Mode 0755 as the kernel stores POSIX modes: marker, three execute bits and
/// the native read and modify bits. Other modes of the image are not taken over.
const PROGRAM: u16 = 0xF311;

fn fill(volume: &Volume, app: &App, plan: &[Entry], stage: &str, progress: &Progress) -> Result<()> {
    let failed = |path: &str| format!("cannot write {}", path);
    let mut buf = anyos_std::vec![0u8; 1 << 20];
    for entry in plan {
        progress.step(0)?;
        match entry {
            Entry::Folder(path) => {
                if fs::mkdir(&format!("{}/{}", stage, path)) != 0 {
                    return Err(failed(path));
                }
            }
            Entry::File(node, path) => {
                let fd = fs::open(&format!("{}/{}", stage, path), fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
                if fd == u32::MAX {
                    return Err(failed(path));
                }
                let result = copy(volume, *node, fd, &mut buf, progress);
                fs::close(fd);
                result.map_err(|e| format!("{}: {}", path, e))?;
                if volume.nodes[*node].mode & 0o100 != 0 && fs::chmod(&format!("{}/{}", stage, path), PROGRAM) != 0 {
                    return Err(failed(path));
                }
            }
            Entry::Link(path, target) => {
                if fs::symlink(target, &format!("{}/{}", stage, path)) != 0 {
                    return Err(failed(path));
                }
            }
        }
    }
    let opens = if app.opens.is_empty() { String::new() } else { format!("opens={}\n", app.opens) };
    let info = format!(
        "id={}\nname={}\nexec=Launch\nversion={}\ncategory=macOS\n\
         capabilities=filesystem,network,audio,display,dll,event,thread,pipe,shm,process\n\
         {}mxe_id={}\n{}{}\n",
        app.id, app.name, app.version, opens, app.id, MARK, app.executable
    );
    let launch = fs::read_to_vec("/System/bin/mxe").map_err(|_| String::from("cannot read /System/bin/mxe"))?;
    let mut files = Vec::from([("Info.conf", info.as_bytes()), ("Launch", &launch)]);
    if let Some(icon) = &app.icon {
        files.push(("Icon.ico", icon));
    }
    for (name, data) in files {
        fs::write_bytes(&format!("{}/{}", stage, name), data).map_err(|_| failed(name))?;
    }
    Ok(())
}

pub fn copy(volume: &Volume, node: usize, fd: u32, buf: &mut [u8], progress: &Progress) -> Result<()> {
    let size = volume.nodes[node].size;
    let mut at = 0;
    while at < size {
        let part = &mut buf[..(size - at).min(1 << 20) as usize];
        volume.read(node, at, part).map_err(text)?;
        let mut done = 0;
        while done < part.len() {
            match fs::write(fd, &part[done..]) {
                0 | u32::MAX => return Err("write error".into()),
                n => done += n as usize,
            }
        }
        at += part.len() as u64;
        progress.step(part.len() as u64)?;
    }
    Ok(())
}

/// Removes a folder. Links are removed, never followed.
fn remove(path: &str) -> bool {
    let mut stat = [0u32; 7];
    if fs::lstat(path, &mut stat) != 0 {
        return false;
    }
    let mut ok = true;
    if stat[0] == 1 && stat[2] & 1 == 0 {
        for item in fs::read_dir(path).into_iter().flatten() {
            let path = format!("{}/{}", path, item.name);
            ok &= if item.is_dir() && !item.is_symlink { remove(&path) } else { fs::unlink(&path) == 0 };
        }
    }
    fs::unlink(path) == 0 && ok
}

fn value(bundle: &str, key: &str) -> Option<String> {
    let info = fs::read_to_string(&format!("{}/Info.conf", bundle)).ok()?;
    info.lines().find_map(|line| line.strip_prefix(key)).map(String::from)
}

/// Accepts a name or the path of a bundle that MXE has installed.
fn bundle(app: &str) -> Result<String> {
    let app = app.trim_end_matches('/');
    let path = if app.starts_with('/') { app.into() } else { format!("{}/{}.app", APPLICATIONS, app.trim_end_matches(".app")) };
    if !path.ends_with(".app") || path.split('/').any(|p| p == "..") || value(&path, MARK).is_none() {
        return Err(format!("{} is not an application installed by MXE", app));
    }
    Ok(path)
}

pub fn program(app: &str) -> Result<String> {
    let path = bundle(app)?;
    let program = value(&path, MARK).unwrap_or_default();
    Ok(format!("{}/{}", path, program))
}

pub fn uninstall(app: &str) -> Result<()> {
    let path = bundle(app)?;
    let _approval = Action::Applications.request().map_err(String::from)?;
    // Out of sight first: an interrupted removal leaves no broken application.
    let stage = format!("{}/.mxe-{}", APPLICATIONS, process::getpid());
    if fs::rename(&path, &stage) != 0 {
        return Err(format!("no permission to remove {}", path));
    }
    let refreshed = libopen::registry::refresh(&path);
    let removed = remove(&stage);
    fs::sync();
    if !removed {
        return Err(format!("some files could not be removed from {}", stage));
    }
    if !refreshed {
        return Err(format!("removed {}, but could not update file associations", path));
    }
    println!("Removed {}", path);
    Ok(())
}

pub fn list() -> Result<()> {
    for item in fs::read_dir(APPLICATIONS).into_iter().flatten().filter(|i| i.name.ends_with(".app")) {
        let path = format!("{}/{}", APPLICATIONS, item.name);
        if value(&path, MARK).is_some() {
            println!("{} {}", item.name.trim_end_matches(".app"), value(&path, "version=").unwrap_or_default());
        }
    }
    Ok(())
}
