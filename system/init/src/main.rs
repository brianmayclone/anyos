#![no_std]
#![no_main]

use anyos_std::format;
use anyos_std::fs;
use anyos_std::i18n::{self, t};
use anyos_std::println;
use anyos_std::process;
use anyos_std::{Box, String};
use libami::{AmiClient, AmiValue};
use libconf_schema::{
    default_bool, default_int, default_string, manifest, migration_bool, RegistryScope, ServiceSchema,
};

use libanyui_client as ui;
use libinstall;
use libupdate::journal;
use ui::Widget;

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

anyos_std::entry!(main);

mod assets;
mod driver_staging;
mod retire_asl;
mod retire_code;
mod user_files;

const POWER_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "profile/power",
    RegistryScope::System,
    1,
    &["config", "scheduler", "rest"],
    &[
        default_int("config/profile", 1),
        default_int("scheduler/placement", 1),
        default_int("scheduler/efficiency_bias", 50),
        default_int("rest/button", 0),
        default_int("rest/lid", 1),
        default_int("rest/display_battery", 5),
        default_int("rest/display_adapter", 15),
        default_int("rest/sleep_battery", 15),
        default_int("rest/sleep_adapter", 0),
        default_int("rest/lock", 1),
    ],
    &[],
);
const POWER_SCHEMA: ServiceSchema<'static> = ServiceSchema::new("init", &POWER_MANIFEST);

const DEFAULT_SWAP_PATH: &str = "/swap";
const DEFAULT_SWAP_SIZE_MB: i64 = 256;
const MIN_SWAP_SIZE_MB: i64 = 8;
const MAX_SWAP_SIZE_MB: i64 = 2047;

const KERNEL_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "kernel",
    RegistryScope::System,
    2,
    &["swap", "versions"],
    &[
        default_bool("swap/enabled", true),
        default_string("swap/path", DEFAULT_SWAP_PATH),
        default_int("swap/size_mb", DEFAULT_SWAP_SIZE_MB),
        default_bool("versions/enabled", true),
        default_int("versions/merge_seconds", 60),
        default_int("versions/largest_file_mb", 1024),
    ],
    // Stored as off where version 1 ran, as nothing could change it yet.
    &[migration_bool(2, "versions/enabled", true)],
);
const KERNEL_SCHEMA: ServiceSchema<'static> = ServiceSchema::new("init", &KERNEL_MANIFEST);

/// The same proportions as the introduction in Settings
const DIALOG_W: u32 = 440;
const HERO_H: u32 = 220;
const DIALOG_H: u32 = HERO_H + 150;
/// Generated at twice the size, see `assets/icons/scenes`.
const HERO: &str = "/System/media/start.png";

// ── Shared state between worker thread and UI ───────────────────────────────

/// Immutable status snapshot published from the worker thread to the UI thread.
///
/// We intentionally publish whole snapshots instead of mutating a shared
/// `static mut` buffer. The previous approach was UB across threads and was
/// especially brittle on ARM64.
struct StatusMessage {
    len: usize,
    bytes: [u8; 128],
}

static STATUS_PTR: AtomicUsize = AtomicUsize::new(0);

/// Progress: 0..100
static PROGRESS: AtomicU32 = AtomicU32::new(0);

/// Worker thread done flag.
static WORKER_DONE: AtomicBool = AtomicBool::new(false);

fn set_status(msg: &str) {
    let len = msg.len().min(128);
    let mut status = Box::new(StatusMessage {
        len,
        bytes: [0u8; 128],
    });
    status.bytes[..len].copy_from_slice(&msg.as_bytes()[..len]);
    let ptr = Box::into_raw(status) as usize;
    let _old = STATUS_PTR.swap(ptr, Ordering::AcqRel);
}

fn get_status(buf: &mut [u8; 128]) -> usize {
    let ptr = STATUS_PTR.load(Ordering::Acquire) as *const StatusMessage;
    if ptr.is_null() {
        return 0;
    }
    let status = unsafe { &*ptr };
    buf[..status.len].copy_from_slice(&status.bytes[..status.len]);
    status.len
}

// ── Service Startup ─────────────────────────────────────────────────────────

fn run_service_manager() {
    let path = "/System/bin/svc";
    let args = "/System/bin/svc start-all --boot";
    let tid = process::spawn(path, args);
    if tid == 0 || tid == u32::MAX {
        println!("init: FAILED to spawn '{}'", path);
    } else {
        #[cfg(target_arch = "x86_64")]
        if anyos_std::sys::boot_display_package() {
            // The compositor waits for init before it opens sign-in. Keep
            // both its event loop and our own splash responsive meanwhile.
            let since = anyos_std::sys::uptime_ms();
            while process::try_waitpid(tid) == process::STILL_RUNNING {
                if anyos_std::sys::uptime_ms().wrapping_sub(since) >= 20_000 {
                    process::detach(tid);
                    break;
                }
                process::sleep(20);
            }
        } else {
            process::detach(tid);
        }
        #[cfg(not(target_arch = "x86_64"))]
        if !process::detach(tid) {
            process::waitpid(tid);
        }
    }
    #[cfg(target_arch = "x86_64")]
    if anyos_std::sys::finish_boot_display() {
        println!("init: no picture from the graphics driver, restarting with the standard display");
        process::reboot();
    }
}

fn wait_for_confd_ready() -> bool {
    set_status("Loading settings…");
    PROGRESS.store(8, Ordering::Release);

    for attempt in 0..200 {
        match AmiClient::connect("init") {
            Ok(mut ami) => match ami.get("svc.confd.ready") {
                Ok(item) => {
                    if matches!(item.value, AmiValue::Bool(true)) {
                        println!("init: confd reported ready");
                        return true;
                    }
                }
                Err(_) => {}
            },
            Err(_) => {}
        }

        if attempt % 5 == 0 && confd_ping_ready() {
            println!("init: confd pipe responded");
            return true;
        }

        if attempt != 0 && attempt % 50 == 0 {
            println!("init: waiting for confd readiness...");
        }
        process::sleep(20);
    }

    println!("init: WARNING - timed out waiting for confd readiness");
    false
}

fn confd_ping_ready() -> bool {
    const REQ_PIPE: &str = "confd";
    // The kernel only lets a program write under its own number.
    let tid = anyos_std::process::getpid();
    let reply_name = format!("confd-{}-0", tid);

    let req_pipe = anyos_std::ipc::pipe_open(REQ_PIPE);
    if req_pipe == 0 || req_pipe == u32::MAX {
        return false;
    }

    let reply_pipe = anyos_std::ipc::pipe_create(&reply_name);
    if reply_pipe == 0 || reply_pipe == u32::MAX {
        return false;
    }

    let written = anyos_std::ipc::pipe_write(req_pipe, format!("{}\t{}\tPING\n", tid, reply_name).as_bytes());
    if written == 0 || written == u32::MAX {
        anyos_std::ipc::pipe_close(reply_pipe);
        return false;
    }

    let mut buf = [0u8; 16];
    for _ in 0..5 {
        let n = anyos_std::ipc::pipe_read(reply_pipe, &mut buf);
        if n == u32::MAX {
            anyos_std::ipc::pipe_close(reply_pipe);
            return false;
        }
        if n > 0 {
            anyos_std::ipc::pipe_close(reply_pipe);
            return &buf[..n as usize] == b"PONG\n";
        }
        process::sleep(1);
    }

    anyos_std::ipc::pipe_close(reply_pipe);
    false
}

fn apply_power_config() {
    let _ = POWER_SCHEMA.register();
    let profile = POWER_SCHEMA
        .read_i64("config/profile")
        .unwrap_or(1)
        .clamp(0, 2) as u32;
    let read = |key, default| POWER_SCHEMA.read_i64(key).unwrap_or(default);
    let minutes = |key, default| read(key, default).clamp(0, 255) as u8;
    let action = |key, default| anyos_std::power::Action::from_index(read(key, default).clamp(0, 3) as u32);
    anyos_std::power::Policy {
        button: action("rest/button", 0),
        lid: action("rest/lid", 1),
        display_off: [minutes("rest/display_battery", 5), minutes("rest/display_adapter", 15)],
        sleep: [minutes("rest/sleep_battery", 15), minutes("rest/sleep_adapter", 0)],
        lock: read("rest/lock", 1) != 0,
    }
    .apply();
    if anyos_std::sys::set_cpu_power_profile(profile) {
        println!("init: applied CPU power profile {}", profile);
    } else {
        println!(
            "init: CPU power profile {} stored for scheduler policy",
            profile
        );
    }
}

fn apply_computer_name() {
    use libconf_schema::computer;
    let saved = computer::schema("init");
    let _ = saved.register();
    if let Some(name) = saved.read_string(computer::NAME).filter(|n| computer::valid(n)) {
        anyos_std::sys::set_hostname(&name);
    }
}

fn apply_kernel_config() {
    apply_swap_config();
    apply_versions_config();
}

/// Earlier versions of files, see `docs/filesystem-versions.md`.
fn apply_versions_config() {
    if !KERNEL_SCHEMA.read_bool("versions/enabled").unwrap_or(false) {
        return;
    }
    let number = |key, other, most| KERNEL_SCHEMA.read_i64(key).unwrap_or(other).clamp(0, most) as u64;
    let settings = anyos_std::fs::versions::Settings {
        enabled: true,
        merge_seconds: number("versions/merge_seconds", 60, 86_400) as u32,
        largest_file: number("versions/largest_file_mb", 1024, 1 << 20) << 20,
    };
    if let Err(e) = anyos_std::fs::versions::configure(&settings) {
        println!("init: no versions of files: {:?}", e);
    }
}

fn apply_swap_config() {
    set_status("Preparing memory…");
    PROGRESS.store(12, Ordering::Release);

    let _ = KERNEL_SCHEMA.register();
    if anyos_std::fs::stat("/System/live", &mut [0; 7]) == 0 {
        // Its disk is in memory or on a stick.
        return;
    }
    let enabled = KERNEL_SCHEMA.read_bool("swap/enabled").unwrap_or(true);
    let path = KERNEL_SCHEMA
        .read_string("swap/path")
        .unwrap_or_else(|| String::from(DEFAULT_SWAP_PATH));

    if path.is_empty() || !path.starts_with('/') {
        println!("init: invalid kernel/swap/path '{}'", path);
        return;
    }

    if !enabled {
        let _ = anyos_std::sys::swapoff(&path);
        println!("init: swap disabled by kernel/swap/enabled");
        return;
    }

    let size_mb = KERNEL_SCHEMA
        .read_i64("swap/size_mb")
        .unwrap_or(DEFAULT_SWAP_SIZE_MB)
        .clamp(MIN_SWAP_SIZE_MB, MAX_SWAP_SIZE_MB) as u32;

    // Native SWAPON can reserve a private, preallocated exFAT stream
    // without physically writing the entire file on the boot path.
    const PREPARE_PRIVATE: u32 = 1 << 31;
    let started = anyos_std::sys::uptime_ms();
    if anyos_std::sys::swapon(&path, PREPARE_PRIVATE | size_mb) == u32::MAX {
        println!("init: failed to enable swap file '{}'", path);
        return;
    }

    println!(
        "init: enabled swap file '{}' ({} MiB) in {} ms",
        path, size_mb, anyos_std::sys::uptime_ms().wrapping_sub(started)
    );
}

// ── Worker thread ───────────────────────────────────────────────────────────

fn worker_entry() {
    let recovering = libinstall::has_pending_upgrade("/");
    if recovering {
        recover_pending_upgrade();
    }
    refresh_loader();
    if libanypkg::install::recover(libanypkg::install::APPLICATIONS) {
        println!("init: finished an interrupted installation of an application");
    }
    retire_asl::migrate(recovering);
    retire_code::migrate(recovering);
    driver_staging::clean(recovering);
    user_files::take_over(recovering, set_status);

    if wait_for_confd_ready() {
        apply_power_config();
        apply_kernel_config();
        apply_computer_name();
    }
    set_status("Starting services…");
    PROGRESS.store(15, Ordering::Release);
    run_service_manager();

    // Done
    set_status("Ready");
    PROGRESS.store(100, Ordering::Release);
    WORKER_DONE.store(true, Ordering::Release);
}

/// Finishes an update during which the power failed. This comes before the first
/// window: `init` and the libraries can be of two releases now.
fn finish_update() {
    match journal::recover(journal::Place { root: "", boot: "/boot" }) {
        Ok(journal::Outcome::Nothing) => {}
        Ok(journal::Outcome::Dropped) => println!("init: an interrupted update had not changed anything"),
        Ok(journal::Outcome::Changed) => {
            println!("init: finished an interrupted update, starting again");
            process::reboot();
        }
        Err(_) => println!("init: the interrupted update could not be finished"),
    }
}

/// The updater of the release before only stored the new boot loader.
fn refresh_loader() {
    match libupdate::loader::refresh() {
        Ok(false) => {}
        Ok(true) => println!("init: updated the boot loader"),
        Err(why) => println!("init: the boot loader stays as it is ({})", why),
    }
}

fn recover_pending_upgrade() {
    set_status("Finishing an interrupted update…");
    PROGRESS.store(2, Ordering::Release);
    println!("init: detected interrupted system upgrade, starting recovery");

    match libinstall::recover_pending_upgrade("/") {
        Ok(restored) => {
            println!(
                "init: recovered interrupted upgrade ({} files restored)",
                restored
            );
            let _ = fs::mkdir("/System/Logs");
            let _ = fs::write_bytes(
                "/System/Logs/upgrade-recovery.log",
                format!(
                    "recovered interrupted upgrade: {} files restored\n",
                    restored
                )
                .as_bytes(),
            );
        }
        Err(err) => {
            println!("init: FAILED to recover interrupted upgrade: {}", err);
            set_status("The update could not be finished.");
        }
    }
}

// ── Main (GUI) ──────────────────────────────────────────────────────────────

fn main() {
    finish_update();
    // Try GUI mode; fall back to headless if anyui is unavailable
    if !ui::init() {
        println!("init: no GUI available, running headless");
        worker_entry();
        return;
    }

    i18n::init();
    let (sw, sh) = ui::screen_size();
    let wx = ((sw as i32 - DIALOG_W as i32) / 2).max(0);
    let wy = ((sh as i32 - DIALOG_H as i32) / 2).max(0);

    let flags = ui::WIN_FLAG_BORDERLESS
        | ui::WIN_FLAG_SHADOW
        | ui::WIN_FLAG_NOT_RESIZABLE
        | ui::WIN_FLAG_NO_CLOSE
        | ui::WIN_FLAG_NO_MINIMIZE
        | ui::WIN_FLAG_NO_MAXIMIZE;
    let win = ui::Window::new_with_flags("System", wx, wy, DIALOG_W, DIALOG_H, flags);

    let tc = ui::theme::colors();
    let hero = ui::ImageView::new(DIALOG_W, HERO_H);
    if let Some((pixels, w, h)) = assets::load_png(HERO) {
        hero.set_pixels(&pixels, w, h);
    }
    hero.set_scale_mode(ui::SCALE_STRETCH);
    hero.set_position(0, 0);
    hero.set_size(DIALOG_W, HERO_H);
    win.add(&hero);
    if let Some((pixels, w, h)) = assets::load_and_scale_logo(56) {
        let logo = ui::ImageView::new(w, h);
        logo.set_pixels(&pixels, w, h);
        logo.set_position((DIALOG_W as i32 - w as i32) / 2, (HERO_H as i32 - h as i32) / 2);
        win.add(&logo);
    }
    let label = |text: &str, y: u32, h: u32, size: u32, color: u32| {
        let label = ui::Label::new(text);
        label.set_position(24, (HERO_H + y) as i32);
        label.set_size(DIALOG_W - 48, h);
        label.set_font_size(size);
        label.set_text_align(ui::TEXT_ALIGN_CENTER);
        label.set_text_color(color);
        win.add(&label);
        label
    };
    label(t("anyOS is starting"), 20, 34, 24, tc.text).set_font(1);
    let status_label = label("", 58, 22, 14, tc.text_secondary);
    let ring = ui::Spinner::new();
    ring.set_size(24, 24);
    ring.set_position((DIALOG_W as i32 - 24) / 2, HERO_H as i32 + 98);
    ring.set_progress(None);
    win.add(&ring);

    // ── Spawn worker thread ──
    let stack_size: usize = 128 * 1024;
    let stack_vec = alloc::vec![0u8; stack_size];
    let stack_base = stack_vec.as_ptr() as usize;
    core::mem::forget(stack_vec);
    #[cfg(target_arch = "x86_64")]
    let stack_top = ((stack_base + stack_size) & !0xF) - 8;
    #[cfg(target_arch = "aarch64")]
    let stack_top = (stack_base + stack_size) & !0xF;
    #[cfg(target_arch = "x86_64")]
    unsafe {
        *(stack_top as *mut usize) = process::thread_exit_stub_addr();
    }
    process::thread_create_with_priority(worker_entry, stack_top, "init/worker", 100);

    // ── Timer: update status label from worker state ──
    let status_id = status_label.id();

    let mut shown = 0;
    ui::set_timer(20, move || {
        let message = STATUS_PTR.load(Ordering::Acquire);
        if message != shown {
            shown = message;
            let mut buf = [0u8; 128];
            let len = get_status(&mut buf);
            if let Ok(msg) = core::str::from_utf8(&buf[..len]) {
                ui::Control::from_id(status_id).set_text(t(msg));
            }
        }

        if WORKER_DONE.load(Ordering::Acquire) {
            ui::quit();
        }
    });

    ui::run();
}
