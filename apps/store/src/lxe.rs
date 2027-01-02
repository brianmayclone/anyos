//! Store install transactions and LXE setup. The worker never accesses anyUI.
//! Windows setup and removal are owned by libmsstore, including confirmation.
use crate::catalog::{self, Entry, Gate};
use crate::reason::NOT_APPROVED;
use crate::{
    apkg,
    progress::{self, Phase},
};
use alloc::{boxed::Box, format, string::String};
use anyos_std::{fs, ipc, process};
use core::{
    cell::UnsafeCell,
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering},
};
use liblxecore::{config::LxeConfig, local_file, readiness, runtime};

fn file(path: &str) -> bool {
    let mut stat = [0; 7];
    fs::stat(path, &mut stat) == 0 && stat[0] == 0 && stat[1] > 0
}

pub fn ready(config: &LxeConfig) -> bool {
    readiness::shell_availability(config).is_ready()
        && file(&format!("{}/usr/bin/env", config.rootfs))
        && file(&format!("{}/usr/bin/apt", config.rootfs))
        && file(&format!("{}/usr/local/bin/lxe-user", config.rootfs))
}

#[derive(PartialEq)]
pub enum Installation {
    Missing,
    Partial,
    Ready,
}

pub fn installation(config: &LxeConfig, id: &str) -> Installation {
    if !files_present(config, id) {
        Installation::Missing
    } else if liblxecore::cli::setup_ready(config, id) == Some(false) {
        Installation::Partial
    } else {
        Installation::Ready
    }
}

// A missing runtime dependency alone does not prove that removal succeeded.
fn files_present(config: &LxeConfig, id: &str) -> bool {
    let present = |path: &str| file(&format!("{}{path}", config.rootfs));
    match id {
        "teams-web" => present("/usr/share/applications/teams-web.desktop")
            && present("/usr/lib/firefox-esr/firefox-esr"),
        "slack-desktop" => present("/usr/lib/slack/slack")
            && present("/usr/lib/slack/resources/app.asar")
            && present("/usr/share/applications/slack.desktop"),
        "minecraft-launcher" => present("/usr/bin/minecraft-launcher"),
        "google-chrome-stable" => present("/opt/google/chrome/chrome"),
        "mosaic" => present("/opt/mosaic"),
        "geekbench" => GEEK_FILES
            .iter()
            .all(|n| present(&format!("/opt/geekbench/{n}"))),
        // The launcher checks its dependencies separately in setup_ready.
        // A missing cache or registry file must leave the app removable.
        "libreoffice" => present("/usr/lib/libreoffice/program/soffice.bin"),
        "gimp" => present("/usr/bin/gimp-2.10"),
        "blender" => present("/usr/bin/blender"),
        _ => runtime::installed_package_path(config, id).is_some_and(|path| file(&path)),
    }
}

/// The base system of LXE has no button to remove it.
pub fn removable(config: &LxeConfig, app: &Entry) -> bool {
    app.remove_command().is_some() && !config.bootstrap_seed.contains(&app.id)
}

pub struct Install {
    pub app: Entry,
    pub update: bool,
    pub setup: bool,
    pub local: Option<String>,
}

type Result = core::result::Result<(), &'static str>;
pub enum Job {
    Linux(Install),
    LinuxRemove(Entry),
    Windows {
        product: libmsstore::Product,
        remove: bool,
    },
    Android {
        id: String,
        remove: bool,
    },
    Mac {
        name: String,
        command: String,
        remove: bool,
    },
    Native {
        package: apkg::PackageInfo,
        remove: bool,
        upgrade: bool,
    },
}

static SETUP: AtomicBool = AtomicBool::new(false);

pub fn setting_up() -> bool {
    SETUP.load(Ordering::Acquire) && progress::first_step()
}

static REQUEST: AtomicPtr<Job> = AtomicPtr::new(ptr::null_mut());
static RESULT: AtomicPtr<Result> = AtomicPtr::new(ptr::null_mut());

/// Exactly one worker can be active. A swap transfers ownership to the reader.
fn take<T>(slot: &AtomicPtr<T>) -> Option<Box<T>> {
    let p = slot.swap(ptr::null_mut(), Ordering::AcqRel);
    (!p.is_null()).then(|| unsafe { Box::from_raw(p) })
}

/// Install log shared between the worker thread and the UI thread.
struct Log(UnsafeCell<String>, AtomicBool);
unsafe impl Sync for Log {}
static LOG: Log = Log(UnsafeCell::new(String::new()), AtomicBool::new(false));
static LOG_VERSION: AtomicU32 = AtomicU32::new(0);
const LOG_MAX: usize = 64 * 1024;

fn with_log<R>(f: impl FnOnce(&mut String) -> R) -> R {
    while LOG
        .1
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        process::yield_cpu();
    }
    let r = f(unsafe { &mut *LOG.0.get() });
    LOG.1.store(false, Ordering::Release);
    r
}

/// Append text to the install log, dropping ANSI escapes and carriage returns.
fn log(text: &str) {
    with_log(|log| {
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\x1b' => {
                    if chars.peek() == Some(&'[') {
                        chars.next();
                        while let Some(&n) = chars.peek() {
                            chars.next();
                            if ('@'..='~').contains(&n) {
                                break;
                            }
                        }
                    }
                }
                '\r' => {}
                c => log.push(c),
            }
        }
        if log.len() > LOG_MAX {
            let mut cut = log.len() - LOG_MAX / 2;
            while !log.is_char_boundary(cut) {
                cut += 1;
            }
            log.drain(..cut);
        }
    });
    LOG_VERSION.fetch_add(1, Ordering::Release);
}

fn log_line(text: &str) {
    log(text);
    log("\n");
}

/// Copy of the current log and a version number that changes with every write.
pub fn log_snapshot() -> (u32, String) {
    (LOG_VERSION.load(Ordering::Acquire), with_log(|l| l.clone()))
}

/// Keep the reason visible when the details window is closed.
pub fn failure_reason() -> Option<String> {
    with_log(|log| crate::reason::of(log))
}

pub fn log_version() -> u32 {
    LOG_VERSION.load(Ordering::Acquire)
}

/// Collects pipe output line by line; machine-readable progress records are
/// not user-facing and stay out of the log.
struct LineLog(alloc::vec::Vec<u8>);

impl LineLog {
    fn feed(&mut self, data: &[u8]) {
        for &b in data {
            if b == b'\n' {
                self.flush();
            } else if self.0.len() < 4096 {
                self.0.push(b);
            }
        }
    }

    fn flush(&mut self) {
        if !self.0.is_empty()
            && !self.0.starts_with(b"LXE-PROGRESS ")
            && !self.0.starts_with(b"AXE-PROGRESS ")
            && !self.0.starts_with(b"MXE-PROGRESS ")
        {
            log_line(&String::from_utf8_lossy(&self.0));
        }
        self.0.clear();
    }
}

pub fn start(request: Job) -> Option<process::Thread> {
    with_log(|l| l.clear());
    match &request {
        Job::Windows { product, remove } => log_line(&format!(
            "{} {}",
            if *remove { "Removing" } else { "Installing" },
            product.name
        )),
        Job::Android { id, remove } => log_line(&format!(
            "{} {}",
            if *remove { "Removing" } else { "Installing" },
            id
        )),
        Job::Mac { name, remove, .. } => log_line(&format!(
            "{} {}",
            if *remove { "Removing" } else { "Installing" },
            name
        )),
        Job::Linux(r) => log_line(&format!("Installing {}", r.app.name)),
        Job::LinuxRemove(app) => log_line(&format!("Removing {}", app.name)),
        Job::Native {
            package, remove, ..
        } => log_line(&format!(
            "{} {}",
            if *remove { "Removing" } else { "Installing" },
            package.name
        )),
    }
    let stages = match &request {
        Job::Linux(r) => {
            let commands = match r.app.id.as_str() {
                "google-chrome-stable" | "minecraft-launcher" => 2,
                _ => 1,
            };
            commands + u32::from(r.setup)
        }
        Job::LinuxRemove(_) | Job::Native { .. } | Job::Android { .. }
        | Job::Mac { .. } | Job::Windows { .. } => 1,
    };
    progress::begin(stages);
    SETUP.store(
        matches!(&request, Job::Linux(r) if r.setup),
        Ordering::Release,
    );
    progress::busy(match &request {
        Job::Linux(r) if r.setup => Phase::Setup,
        Job::LinuxRemove(_)
        | Job::Windows { remove: true, .. }
        | Job::Native { remove: true, .. }
        | Job::Android { remove: true, .. }
        | Job::Mac { remove: true, .. } => Phase::Remove,
        Job::Native { .. } | Job::Mac { .. } | Job::Windows { .. } => Phase::Download,
        _ => Phase::Install,
    });
    REQUEST.store(Box::into_raw(Box::new(request)), Ordering::Release);
    let worker = process::Thread::spawn_with_stack(worker, 512 * 1024, "store-installer").ok();
    if worker.is_none() {
        drop(take(&REQUEST));
    }
    worker
}

fn worker() {
    let Some(request) = take(&REQUEST) else {
        return;
    };
    let windows_removal = match request.as_ref() {
        Job::Windows { remove, .. } => Some(*remove),
        _ => None,
    };
    let result = match *request {
        Job::Linux(request) => install(&request)
            .map_err(|error| crate::reason::linux_install(error, request.local.is_some(), request.update)),
        Job::LinuxRemove(app) => remove(&app),
        Job::Windows { product, remove } => windows(&product, remove),
        Job::Android { id, remove } => {
            if !crate::android::valid_id(&id) {
                Err("Invalid Android package name.")
            } else {
                run_subsystem(
                    &format!("axe {} {id}", if remove { "remove" } else { "install" }),
                    &AXE,
                )
            }
        }
        Job::Mac { command, .. } => run_subsystem(&command, &MXE),
        Job::Native {
            package,
            remove,
            upgrade,
        } => native(&package, remove, upgrade),
    };
    match &result {
        Ok(()) => log_line("Done."),
        Err(e) => log_line(&format!("ERROR: {e}")),
    }
    let result = match windows_removal {
        Some(remove) => result.map_err(|error| crate::reason::windows(error, remove)),
        None => result,
    };
    RESULT.store(Box::into_raw(Box::new(result)), Ordering::Release);
}

pub fn finish() -> Result {
    take(&RESULT)
        .map(|result| *result)
        .unwrap_or(Err("The installer stopped unexpectedly."))
}

/// A failed setup may already have changed the system. Never run it twice,
/// including when the account declined authorization or setup needs a restart.
fn windows(product: &libmsstore::Product, remove: bool) -> Result {
    if remove {
        libmsstore::remove(product)?;
    } else {
        log_line("Downloading the Windows installer and checking its SHA-256 digest.");
        libmsstore::install(product, |done, total| {
            progress::windows_download(done, total);
            if done == total && total != 0 {
                log_line("Download complete. Waiting for verification and setup.");
            }
        })?;
    }
    Ok(())
}

fn native(package: &apkg::PackageInfo, remove: bool, upgrade: bool) -> Result {
    let name = &package.name;
    if remove {
        if apkg::remove_package(name) == 0
            && !apkg::load_installed()
                .iter()
                .any(|entry| entry.name == *name)
        {
            return Ok(());
        }
        return Err("Failed to remove");
    }
    if !apkg::download_package(package, progress::download, 0) {
        return Err("Download failed.");
    }
    progress::busy(Phase::Unpack);
    let status = if upgrade {
        apkg::upgrade_package(name)
    } else {
        apkg::install_package(name)
    };
    if status != 0
        || apkg::get_status(package, &apkg::load_installed()) != apkg::PkgStatus::Installed
    {
        return Err("Failed to install");
    }
    Ok(())
}

fn run(command: &str) -> Result {
    run_subsystem(command, &LXE)
}

/// A program that installs the software of one platform.
struct Subsystem {
    name: &'static str,
    path: &'static str,
    /// It reports its progress only when asked.
    ask: bool,
    approval_failed: Option<(u32, &'static str)>,
    start: &'static str,
    failed: &'static str,
}

const LXE: Subsystem = Subsystem {
    name: "lxe",
    path: "/System/bin/lxe",
    ask: true,
    approval_failed: Some((liblxecore::daemon::APPROVAL_FAILED, NOT_APPROVED)),
    start: "Could not start the Linux environment.",
    failed: "The installation failed.",
};
const AXE: Subsystem = Subsystem {
    name: "axe",
    path: "/System/bin/axe",
    ask: false,
    approval_failed: None,
    start: "Could not start the Android environment.",
    failed: "The Android environment could not complete the request. See Details.",
};
const MXE: Subsystem = Subsystem {
    name: "mxe",
    path: "/System/bin/mxe",
    ask: false,
    approval_failed: Some((libmxecore::NOT_APPROVED, crate::reason::APPROVAL_MISSING)),
    start: "Could not start the macOS environment.",
    failed: "The macOS environment could not complete the request. See Details.",
};

fn run_subsystem(command: &str, tool: &Subsystem) -> Result {
    let (path, error) = (tool.path, tool.start);
    // LXE also uses --progress to report a denied request as exit 77.
    // Keep it even if the progress pipe cannot be created.
    let progress_args = tool.ask.then(|| command.replacen("lxe ", "lxe --progress ", 1));
    let args = progress_args.as_deref().unwrap_or(command);
    if args.len() >= process::ARGS_MAX {
        return Err("The file path is too long.");
    }
    let pipe = ipc::pipe_create(&format!("store-lxe-{}", process::getpid()));
    log_line(&format!("$ {command}"));
    let code = if pipe == 0 || pipe == u32::MAX {
        let tid = process::spawn(path, args);
        if matches!(tid, 0 | u32::MAX) {
            log_line(error);
            return Err(error);
        }
        process::waitpid(tid)
    } else {
        let tid = process::spawn_piped(path, args, pipe);
        if matches!(tid, 0 | u32::MAX) {
            ipc::pipe_close(pipe);
            log_line(error);
            return Err(error);
        }
        let mut decoder = progress::Decoder::new();
        let mut lines = LineLog(alloc::vec::Vec::new());
        let mut data = [0; 2048];
        let status = loop {
            let n = ipc::pipe_read(pipe, &mut data);
            if n > 0 && n != u32::MAX {
                decoder.feed(&data[..n as usize]);
                lines.feed(&data[..n as usize]);
                continue;
            }
            let status = process::try_waitpid(tid);
            if status != process::STILL_RUNNING {
                break status;
            }
            process::sleep(25);
        };
        lines.flush();
        ipc::pipe_close(pipe);
        status
    };
    if let Some((_, message)) = tool.approval_failed.filter(|(status, _)| *status == code) {
        return Err(message);
    }
    if code != 0 {
        log_line(&format!("{} exited with code {code}", tool.name));
        return Err(tool.failed);
    }
    Ok(())
}

/// Sets up LXE in the same process, so one approval covers both.
fn run_first(command: &str, setup: bool) -> Result {
    if !setup {
        return run(command);
    }
    run(&command.replacen("lxe ", "lxe --with-setup ", 1))
}

fn install(request: &Install) -> Result {
    let mut cfg = LxeConfig::load();
    let local = request.local.as_deref().unwrap_or("");
    let setup = !ready(&cfg) && request.setup;
    // Validate local imports before asking to set up Linux. Keep the checked
    // bytes so a later change to the selected path cannot change the import.
    enum Source {
        Download,
        Local(alloc::vec::Vec<u8>),
        Package,
    }
    let source = match request.app.id.as_str() {
        "geekbench" => Source::Download,
        "mosaic" => Source::Local(read_mosaic(local)?),
        _ if setup => {
            install_package(&request.app, local, true)?;
            return verify(&LxeConfig::load(), &request.app);
        }
        _ => Source::Package,
    };
    if setup {
        run("lxe setup")?;
        cfg = LxeConfig::load();
    }
    match catalog::gate(ready(&cfg), request.setup) {
        Gate::Install => {}
        Gate::OfferSetup | Gate::Failed => {
            return Err("The Linux environment is unavailable. Reopen this app to set it up.")
        }
    }
    if request.setup {
        progress::advance();
    }
    SETUP.store(false, Ordering::Release);
    progress::busy(Phase::Install);
    match source {
        Source::Download => geekbench(&mut cfg)?,
        Source::Local(binary) => mosaic(&mut cfg, &binary)?,
        Source::Package => install_package(&request.app, local, false)?,
    }
    verify(&cfg, &request.app)
}

fn install_package(app: &Entry, local: &str, setup: bool) -> Result {
    match app.id.as_str() {
        "google-chrome-stable" | "minecraft-launcher" => vendor_deb(&app.id, local, setup),
        _ => run_first(&app.command().ok_or("Invalid Debian package name.")?, setup),
    }
}

fn verify(cfg: &LxeConfig, app: &Entry) -> Result {
    if installation(cfg, &app.id) != Installation::Ready {
        log_line("Expected files are missing after installation.");
        return Err("The installed files could not be verified.");
    }
    Ok(())
}

fn remove(app: &Entry) -> Result {
    let command = app.remove_command().ok_or("Failed to remove")?;
    // The messages of an installation do not fit here.
    run(&command).map_err(|error| match error {
        NOT_APPROVED => crate::reason::APPROVAL_MISSING,
        _ => "Failed to remove",
    })?;
    if files_present(&LxeConfig::load(), &app.id) {
        return Err("Failed to remove");
    }
    Ok(())
}

// Reject an obvious wrong file before asking to set up Linux. LXE still
// checks the archive and the requested package ID at installation time.
fn debian_header(path: &str) -> bool {
    use fs::Read;
    let mut head = [0; local_file::HEAD];
    let Ok(mut input) = fs::File::open(path) else { return false };
    let mut remaining = &mut head[..];
    while !remaining.is_empty() {
        let n = match input.read(remaining) {
            Ok(0) | Err(_) => return false,
            Ok(n) => n,
        };
        remaining = &mut remaining[n..];
    }
    local_file::kind(&head) == local_file::Kind::Debian
}

fn vendor_deb(id: &str, path: &str, setup: bool) -> Result {
    if !path.starts_with('/')
        || local_file::strip_deb_suffix(path).is_none()
        || path.len() > fs::PATH_MAX
        || path.chars().any(char::is_control)
        || !file(path)
        || !debian_header(path)
    {
        return Err("Choose a local .deb file.");
    }
    // Resolve all dependencies in one LXE transaction before the local package.
    const MINECRAFT: &str = concat!(
        "lxe apt install -y base-files libc-bin coreutils dash bash default-jre libgtk-3-0 libnspr4 libnss3 libxss1 libxtst6 libx11-xcb1 libgbm1 libasound2 wget libcurl4 fontconfig fonts-dejavu-core ca-certificates ",
        "libopengl0 libgl1-mesa-dri libglx-mesa0 libegl1 libsecret-1-0 hostname libvulkan1 mesa-vulkan-drivers",
    );
    const CHROME: &str = concat!(
        "lxe apt install -y libgtk-3-0 libnss3 libgbm1 libasound2 libvulkan1 libxkbcommon0 libgl1 libglx-mesa0 fontconfig libxcomposite1 libxdamage1 libxfixes3 libxrandr2 libudev1 ",
        "fonts-liberation ca-certificates libcups2 libatk-bridge2.0-0 libatspi2.0-0 libcurl4 libdbus-1-3 libexpat1 libnspr4 libpango-1.0-0 wget xdg-utils",
    );
    const _: () = {
        const LIMIT: usize = process::ARGS_MAX - 1 - " --with-setup --progress".len();
        assert!(MINECRAFT.len() <= LIMIT && CHROME.len() <= LIMIT);
    };
    let dependencies = if id == "minecraft-launcher" { MINECRAFT } else { CHROME };
    run_first(dependencies, setup)?;
    progress::advance();
    run(&format!("lxe pkg install-for {id} {path}"))
}

const WRITE_ERROR: &str = "Could not save the application files.";
const UNAVAILABLE: &str = "The Linux environment is not available. Try again.";

// Direct imports request a write lease in this process, so they receive
// the authorization error itself instead of the LXE command's exit code.
fn write_request_error(error: String) -> &'static str {
    match error.as_str() {
        anyos_std::authorization::NOT_APPROVED => NOT_APPROVED,
        _ => UNAVAILABLE,
    }
}

/// Create directories only under the configured root and never traverse guest
/// symlinks when importing an application.
fn directory(root: &str, relative: &str) -> core::result::Result<String, &'static str> {
    let mut path = String::from(root);
    for name in relative.split('/') {
        path.push('/');
        path.push_str(name);
        let mut st = [0; 7];
        if fs::lstat(&path, &mut st) != 0 && fs::mkdir(&path) != 0 {
            return Err(WRITE_ERROR);
        }
        if fs::lstat(&path, &mut st) != 0 || st[0] != 1 || st[2] & 1 != 0 {
            return Err(WRITE_ERROR);
        }
    }
    Ok(path)
}

fn create(path: &str, bytes: &[u8], mode: u16) -> Result {
    if fs::lstat(path, &mut [0; 7]) == 0 {
        return Err("A file already exists at the installation path.");
    }
    if fs::write_bytes(path, bytes).is_err() || fs::chmod(path, mode) != 0 {
        let _ = fs::unlink(path);
        return Err(WRITE_ERROR);
    }
    Ok(())
}

fn read_mosaic(path: &str) -> core::result::Result<alloc::vec::Vec<u8>, &'static str> {
    let mut st = [0; 7];
    if fs::stat(path, &mut st) != 0 || st[0] != 0 || st[1] > 16 * 1024 * 1024 {
        return Err("Choose the Linux x86-64 build of Mosaic.");
    }
    let binary = fs::read_to_vec(path).map_err(|_| "Could not read the file.")?;
    if !runtime::is_x86_64_executable(&binary) {
        return Err("Choose the Linux x86-64 build of Mosaic.");
    }
    Ok(binary)
}

fn mosaic(config: &mut LxeConfig, binary: &[u8]) -> Result {
    let lease = liblxecore::daemon::acquire_write(config, "store-mosaic").map_err(write_request_error)?;
    let dest = directory(&config.rootfs, "opt")?;
    let apps = directory(&config.rootfs, "usr/share/applications")?;
    let path = format!("{dest}/mosaic");
    create(&path, binary, 0o755)?;
    if let Err(e)=create(&format!("{apps}/anyos-mosaic.desktop"),b"[Desktop Entry]\nType=Application\nName=Mosaic Studio\nExec=/opt/mosaic\nTerminal=false\n",0o644){
        let _=fs::unlink(&path);
        return Err(e);
    }
    lease.release();
    progress::busy(Phase::UpdateApps);
    run("lxe apps")
}

// This is the same unmodified Linux x64 package as scripts/stage-compat-apps.py.
// Never accept URLs, hashes or extraction paths from the online catalog.
const GEEK_URL: &str = "https://geekbench-cdn.b-cdn.net/Geekbench-7.1.2-Linux.tar.gz";
const GEEK_SHA256: &str = "95bf6b6daaa69114fec0f512220e2465600151bd75af799a6548dcf427247c5f";
const GEEK_FILES: [&str; 3] = ["geekbench7", "geekbench_x86_64", "geekbench-workload.plxr"];

fn geekbench(config: &mut LxeConfig) -> Result {
    progress::busy(Phase::Download);
    let archive = format!("{}/.geekbench-{}.tar.gz", config.cache, process::getpid());
    if !libzip_client::init() || fs::lstat(&archive, &mut [0; 7]) == 0 {
        return Err(WRITE_ERROR);
    }
    // Only an approved installation may write to the cache.
    let lease = liblxecore::daemon::acquire_write(config, "store-geekbench").map_err(write_request_error)?;
    let result = if libhttp_client::download_progress(GEEK_URL, &archive, progress::download, 0) {
        progress::busy(Phase::Unpack);
        extract_geekbench(config, &archive)
    } else {
        Err("Geekbench download failed.")
    };
    let _ = fs::unlink(&archive);
    lease.release();
    result
}

fn extract_geekbench(config: &mut LxeConfig, archive: &str) -> Result {
    const INVALID: &str = "Geekbench package verification failed.";
    let mut st = [0; 7];
    if fs::stat(archive, &mut st) != 0 || st[1] > 256 * 1024 * 1024 {
        return Err(INVALID);
    }
    let bytes = fs::read_to_vec(archive).map_err(|_| INVALID)?;
    if !crate::sha256_matches(&bytes, GEEK_SHA256) {
        return Err(INVALID);
    }
    let tar = libzip_client::TarReader::from_bytes(&bytes).ok_or(INVALID)?;
    let dir = directory(&config.rootfs, "opt")?;
    let dest = format!("{dir}/geekbench");
    let stage = format!("{dir}/.geekbench-{}", process::getpid());
    if fs::lstat(&dest, &mut [0; 7]) == 0 || fs::mkdir(&stage) != 0 {
        return Err(WRITE_ERROR);
    }
    let result = (|| {
        for index in 0..tar.entry_count() {
            if !matches!(tar.entry_typeflag(index), 0 | 48) {
                continue;
            }
            let name = tar.entry_name(index);
            let name = name.rsplit('/').next().ok_or(INVALID)?;
            if name.is_empty() || name.starts_with('.') || name.contains('\\') {
                return Err(INVALID);
            }
            let path = format!("{stage}/{name}");
            let mode = if tar.entry_mode(index) & 0o111 != 0 {
                0o755
            } else {
                0o644
            };
            if !tar.extract_to_file(index, &path) || fs::chmod(&path, mode) != 0 {
                return Err(WRITE_ERROR);
            }
        }
        if !GEEK_FILES
            .iter()
            .all(|name| file(&format!("{stage}/{name}")))
        {
            return Err(INVALID);
        }
        if fs::rename(&stage, &dest) != 0 {
            return Err(WRITE_ERROR);
        }
        Ok(())
    })();
    if result.is_err() {
        if let Ok(files) = fs::read_dir(&stage) {
            for file in files {
                if file.is_file() {
                    let _ = fs::unlink(&format!("{stage}/{}", file.name));
                }
            }
        }
        let _ = fs::unlink(&stage);
    }
    result
}
