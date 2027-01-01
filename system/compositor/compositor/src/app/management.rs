//! Management thread event loop.

use anyos_std::ipc;
use anyos_std::println;
use anyos_std::process;
use anyos_std::sys;
use anyos_std::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use crate::config;
use crate::desktop::wallpaper;
use crate::render::{acquire_lock, desktop_ref, release_lock, signal_render};
use libconf::{ConfClient, ConfValue, RegistryScope};

use super::visit::Visit;
use super::disk;
use super::ipc::{emit_to_registered_apps, emit_to_target, handle_ipc_commands};
use super::session::perform_logout;
use super::shutdown::perform_shutdown;
use super::system_events::handle_system_events;

const SERVICE_STATE_IDLE: u32 = 0;
const SERVICE_STATE_STARTING: u32 = 1;
const SERVICE_STATE_DONE: u32 = 2;
const SERVICE_STATE_FAILED: u32 = 3;

static SESSIONHOST_STATE: AtomicU32 = AtomicU32::new(SERVICE_STATE_IDLE);
static SESSIONHOST_TID: AtomicU32 = AtomicU32::new(u32::MAX);

fn sessionhost_spawner_entry() {
    println!("compositor: starting required service '/System/Sessionhost'...");
    let tid = process::spawn("/System/Sessionhost", "");
    if tid != 0 && tid != u32::MAX {
        let _ = process::detach(tid);
        SESSIONHOST_TID.store(tid, Ordering::Release);
        SESSIONHOST_STATE.store(SERVICE_STATE_DONE, Ordering::Release);
        println!(
            "compositor: required service launched '/System/Sessionhost' (TID={})",
            tid
        );
    } else {
        SESSIONHOST_TID.store(u32::MAX, Ordering::Release);
        SESSIONHOST_STATE.store(SERVICE_STATE_FAILED, Ordering::Release);
        println!("compositor: WARNING — required service failed '/System/Sessionhost'");
    }
}

fn launch_sessionhost_async() {
    if SESSIONHOST_STATE
        .compare_exchange(
            SERVICE_STATE_IDLE,
            SERVICE_STATE_STARTING,
            Ordering::AcqRel,
            Ordering::Acquire,
        )
        .is_err()
    {
        return;
    }

    let stack_size: usize = 32 * 1024;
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

    let tid = process::thread_create_with_priority(
        sessionhost_spawner_entry,
        stack_top,
        "compositor/sessionhost-spawn",
        80,
    );
    if tid == 0 {
        SESSIONHOST_STATE.store(SERVICE_STATE_FAILED, Ordering::Release);
        println!("compositor: WARNING — could not create Sessionhost spawner thread");
    }
}

fn collect_sessionhost_tid(service_tids: &mut Vec<u32>) {
    if SESSIONHOST_STATE.load(Ordering::Acquire) != SERVICE_STATE_DONE {
        return;
    }
    let tid = SESSIONHOST_TID.swap(u32::MAX, Ordering::AcqRel);
    if tid != u32::MAX && !service_tids.contains(&tid) {
        service_tids.push(tid);
    }
}

fn reset_sessionhost_tracking_after_logout() {
    if SESSIONHOST_STATE.load(Ordering::Acquire) == SERVICE_STATE_STARTING {
        return;
    }
    SESSIONHOST_TID.store(u32::MAX, Ordering::Release);
    SESSIONHOST_STATE.store(SERVICE_STATE_IDLE, Ordering::Release);
}

pub(crate) fn management_loop(
    compositor_channel: u32,
    compositor_sub: u32,
    sys_sub: u32,
    init_pending: &mut bool,
    login_tid: &mut u32,
    login_pending: &mut bool,
    dock_spawned: &mut bool,
    service_tids: &mut Vec<u32>,
) {
    let mut cursor_cmds = anyos_std::Vec::new();
    let mut events_buf = [[0u32; 5]; 256];
    let mut ipc_buf = [0u32; 5];
    let mut login_retries: u32 = 0;
    let mut login_failed = false;
    let mut setup = super::new_devices::Setup::default();
    // Reading the profile takes a while when all services start. The pointer
    // must move meanwhile, so it runs beside this loop, and `disk` starts the
    // programs of the desktop.
    let mut session_due = false;
    // ConfD can wait seconds for a slow disk. What it is asked for before the
    // login screen and between login and session has threads of its own too.
    let mut login_programs: Option<process::Thread> = None;
    let mut login_due = false;
    let mut login_asked = false;
    let mut logout_since: Option<u32> = None;
    let mut signed_in: Option<u32> = None;
    let mut last_login: Option<process::Thread> = None;
    let mut profile: Option<process::Thread> = None;
    let mut visit = None;
    if !*init_pending && !*login_pending && !*dock_spawned {
        before_login(&mut visit, &mut login_due, &mut login_programs);
    }
    const MAX_LOGIN_RETRIES: u32 = 10;

    let boot_start_ms: u32 = sys::uptime_ms();
    let boot_redraw_schedule: [u32; 2] = [250, 1000];
    let mut boot_redraw_idx: usize = 0;

    let mut mgmt_loops: u32 = 0;
    let mut mgmt_input: u32 = 0;
    let mut mgmt_ipc: u32 = 0;
    let mut mgmt_sys: u32 = 0;
    let mut mgmt_idle: u32 = 0;
    let mut resume_system = false;
    let mut last_input_poll = None;
    let mut last_gap_report = None;
    let mut mgmt_last_report: u32 = sys::uptime_ms();
    let mut last_reap_ms: u32 = 0;
    const REAP_INTERVAL_MS: u32 = 250;
    let mut last_display_poll_ms: u32 = 0;
    const DISPLAY_POLL_INTERVAL_MS: u32 = 100;
    let mut last_input_cfg_poll_ms: u32 = 0;
    const INPUT_CFG_POLL_INTERVAL_MS: u32 = 500;
    let mut last_cursor_report_ms: u32 = sys::uptime_ms();
    const CURSOR_REPORT_INTERVAL_MS: u32 = 15_000;
    const BOOT_EVENT_WAIT_MS: u32 = 50;
    const IDLE_INPUT_WAIT_MS: u32 = 16;
    const ACTIVE_INPUT_WAIT_MS: u32 = 8;
    const INPUT_WAIT_STALL_LOG_MS: u32 = 75;
    const INPUT_PROCESS_STALL_LOG_MS: u32 = 50;
    const INPUT_SUBMIT_STALL_LOG_MS: u32 = 50;

    loop {
        let now_ms = sys::uptime_ms();
        collect_sessionhost_tid(service_tids);
        if now_ms.wrapping_sub(mgmt_last_report) >= 30000 {
            println!(
                "MGMT-STATS: loops={} input={} ipc={} sys={} idle={}",
                mgmt_loops, mgmt_input, mgmt_ipc, mgmt_sys, mgmt_idle
            );
            mgmt_loops = 0;
            mgmt_input = 0;
            mgmt_ipc = 0;
            mgmt_sys = 0;
            mgmt_idle = 0;
            mgmt_last_report = now_ms;
        }
        mgmt_loops += 1;

        // Periodic cursor heartbeat: where is the mouse and which
        // monitor does the compositor currently believe owns it?
        // Fires every 15 s so the serial log carries a baseline trace
        // alongside the per-event [cursor] output transitions.
        if now_ms.wrapping_sub(last_cursor_report_ms) >= CURSOR_REPORT_INTERVAL_MS {
            last_cursor_report_ms = now_ms;
            acquire_lock();
            let desktop = unsafe { desktop_ref() };
            let mx = desktop.mouse_x;
            let my = desktop.mouse_y;
            let outputs_len = desktop.compositor.outputs.len();
            let mut hit: Option<(u32, i32, i32, u32, u32)> = None;
            for o in desktop.compositor.outputs.iter() {
                if mx >= o.virtual_x
                    && my >= o.virtual_y
                    && mx < o.virtual_x + o.fb_width as i32
                    && my < o.virtual_y + o.fb_height as i32
                {
                    hit = Some((
                        o.id,
                        mx - o.virtual_x,
                        my - o.virtual_y,
                        o.fb_width,
                        o.fb_height,
                    ));
                    break;
                }
            }
            release_lock();
            match hit {
                Some((id, lx, ly, w, h)) => println!(
                    "[cursor-hb] virt=({},{}) on M{} ({}x{}) local=({},{}) outputs={}",
                    mx, my, id, w, h, lx, ly, outputs_len
                ),
                None => println!(
                    "[cursor-hb] virt=({},{}) off-screen (no output contains it) outputs={}",
                    mx, my, outputs_len
                ),
            }
        }

        // Drain/coalesce hot-plug and layout changes, then remap once.
        if now_ms.wrapping_sub(last_display_poll_ms) >= DISPLAY_POLL_INTERVAL_MS {
            use anyos_std::display::DisplayEvent;
            last_display_poll_ms = now_ms;
            let mut remap = false;
            let mut primary_scale = None;
            let (mut hotplug, mut mode) = (false, false);
            loop {
                match anyos_std::display::poll_event() {
                    DisplayEvent::None => break,
                    DisplayEvent::LayoutApplied {
                        scale,
                        remap: changed,
                    } => {
                        primary_scale = Some(scale);
                        remap |= changed;
                    }
                    DisplayEvent::HotplugChanged => {
                        remap = true;
                        hotplug = true;
                    }
                    DisplayEvent::PreferredModeChanged { .. } => {
                        remap = true;
                        mode = true;
                    }
                }
            }
            // Only this loop reads the kernel's events, so it tells the
            // owner of the layout. Neither call waits for an answer.
            if hotplug {
                libdisplay_client::notify_hotplug();
            } else if mode {
                libdisplay_client::notify_mode_change();
            }
            if remap || primary_scale.is_some() {
                acquire_lock();
                let desktop = unsafe { desktop_ref() };
                // Compute maximized client bounds once at the final DPI
                // instead of first sending a resize at the old DPI.
                let event = primary_scale.and_then(super::ipc::update_scale);
                if remap {
                    desktop.handle_resolution_change();
                }
                if event.is_some() {
                    desktop.handle_scale_change();
                }
                desktop.refresh_outputs_and_reflow();
                desktop.compositor.damage_all();
                release_lock();
                if let Some(event) = event {
                    emit_to_registered_apps(&event);
                }
                signal_render();
            }
        }

        // NOTE: Earlier we re-read the input prefs from confd here every
        // 500 ms so live changes from the settings app would propagate
        // without a compositor restart. That turned out to be very
        // expensive in practice — `read_i64` on a key that confd hasn't
        // answered yet blocks for `SINGLE_LINE_TIMEOUT_MS` (5 s) per
        // call, and this poll fires on the same management thread that
        // dispatches `process_input`. With confd briefly unreachable
        // (e.g. during first boot, before the daemon has loaded its DB)
        // every tick blocked the input pipeline for tens of seconds —
        // visible as cursor "spotting" instead of a continuous trail.
        //
        // The initial values are loaded once in `bootstrap.rs` after
        // confd's brief readiness window, which is sufficient until we
        // wire a confd-watch / push-notification path. Settings-app
        // changes currently require a compositor restart; that will be
        // fixed when the watch path is in.
        let _ = last_input_cfg_poll_ms;
        let _ = INPUT_CFG_POLL_INTERVAL_MS;

        if boot_redraw_idx < boot_redraw_schedule.len() {
            let elapsed = now_ms.wrapping_sub(boot_start_ms);
            if elapsed >= boot_redraw_schedule[boot_redraw_idx] {
                acquire_lock();
                let desktop = unsafe { desktop_ref() };
                desktop.compositor.damage_all();
                release_lock();
                signal_render();
                println!(
                    "compositor: boot watchdog redraw #{} ({}ms)",
                    boot_redraw_idx + 1,
                    elapsed
                );
                boot_redraw_idx += 1;
            }
        }

        let timeout = if resume_system {
            0
        } else if session_due || login_due || signed_in.is_some() {
            ACTIVE_INPUT_WAIT_MS
        } else if *init_pending || *login_pending {
            BOOT_EVENT_WAIT_MS
        } else {
            acquire_lock();
            let desktop = unsafe { desktop_ref() };
            let pointer_active = desktop.dragging.is_some()
                || desktop.resizing.is_some()
                || desktop.global_drag.is_some()
                || desktop.mouse_buttons != 0;
            release_lock();
            if pointer_active {
                ACTIVE_INPUT_WAIT_MS
            } else {
                IDLE_INPUT_WAIT_MS
            }
        };
        let wait_start_ms = sys::uptime_ms();
        ipc::evt_chan_wait(compositor_channel, compositor_sub, timeout);
        let wait_end_ms = sys::uptime_ms();
        let wait_elapsed_ms = wait_end_ms.wrapping_sub(wait_start_ms);

        // Check whether init has exited.  The management thread performs the
        // reap itself so the subsequent login spawn happens from the same
        // thread that owns the boot state transition.
        if *init_pending && super::bootstrap::poll_init_done() {
            let code = super::bootstrap::init_exit_code();
            println!("compositor: init completed (exit={})", code);
            *init_pending = false;
            before_login(&mut visit, &mut login_due, &mut login_programs);
        }
        if visit.as_mut().is_some_and(|v: &mut Visit| !v.goes_on()) {
            before_login(&mut visit, &mut login_due, &mut login_programs);
        }

        if login_due && !login_asked && login_programs.as_mut().is_none_or(|t| t.try_join().is_some()) {
            login_programs = None;
            login_asked = true;

            let (programs, scale) = unsafe { core::mem::take(&mut *(&raw mut LOGIN_CONFIG)) };
            if super::bootstrap::RETRY_SCALE.swap(false, Ordering::AcqRel) {
                let saved = scale.filter(config::LoginScale::still_primary);
                if let Some(scale) = saved.and_then(|s| super::ipc::apply_scale(s.percent, Some(100))) {
                    println!("compositor: restored DPI scale after init: {}%", scale);
                }
            }
            println!("compositor: spawning login...");
            disk::open_login(programs);
        }

        if let Some(new_login) = disk::login() {
            login_due = false;
            login_asked = false;
            if new_login != u32::MAX {
                *login_tid = new_login;
                *login_pending = true;
                println!(
                    "compositor: login spawned (TID={}), waiting for authentication...",
                    new_login
                );
            } else {
                println!("compositor: WARNING — /System/login could not be spawned");
            }
        }

        if *login_pending {
            let status = process::try_waitpid(*login_tid);
            if status != process::STILL_RUNNING {
                let is_crash = status > 128 && status < 256;
                let is_cancelled = status == u32::MAX || super::bootstrap::no_account(*login_tid, status);

                if is_crash || is_cancelled {
                    login_retries += 1;
                    if is_crash {
                        println!(
                            "compositor: login crashed (exit={}), attempt {}/{}",
                            status, login_retries, MAX_LOGIN_RETRIES
                        );
                    } else {
                        println!(
                            "compositor: login exited without authentication, attempt {}/{}",
                            login_retries, MAX_LOGIN_RETRIES
                        );
                    }

                    if login_retries >= MAX_LOGIN_RETRIES {
                        println!(
                            "compositor: FATAL — login failed {} times, giving up",
                            MAX_LOGIN_RETRIES
                        );
                        *login_pending = false;
                        login_failed = true;
                    } else {
                        let new_tid = super::bootstrap::spawn_sign_in();
                        if new_tid != u32::MAX {
                            *login_tid = new_tid;
                            println!("compositor: login re-spawned (TID={})", new_tid);
                        } else {
                            println!("compositor: FATAL — cannot re-spawn login");
                            *login_pending = false;
                            login_failed = true;
                        }
                    }
                } else {
                    *login_pending = false;
                    let exit_uid = status;
                    println!("compositor: authentication complete, uid={}", exit_uid);

                    // System-scoped state belongs to the login transition.
                    // Write it before switching user scope.
                    signed_in = Some(exit_uid);
                    SIGNED_IN_UID.store(exit_uid, Ordering::Release);
                    last_login = process::Thread::spawn_with_stack(save_last_login, 256 * 1024, "compositor/last-login").ok();
                    if last_login.is_none() {
                        save_last_login();
                    }
                }
            }
        }

        if signed_in.is_some() && last_login.as_mut().is_none_or(|t| t.try_join().is_some()) {
            last_login = None;
            if let Some(exit_uid) = signed_in.take() {
                let mut name_buf = [0u8; 32];
                let username = user_name(exit_uid, &mut name_buf);
                if exit_uid != 0 {
                    process::set_identity(exit_uid as u16);
                    println!("compositor: identity switched to uid={}", exit_uid);
                }

                let uid = process::getuid();
                if uid as u32 != exit_uid || username.is_none() {
                    println!("compositor: refusing session after identity switch failed");
                    login_failed = true;
                    continue;
                }
                acquire_lock();
                unsafe { desktop_ref() }.set_session(true);
                release_lock();
                if let Some(username) = username {
                    anyos_std::env::set("USER", username);
                    let mut buf = [0; 128];
                    let len = process::gethomedir(uid, &mut buf) as usize;
                    if let Some(home) =
                        buf.get(..len).and_then(|b| core::str::from_utf8(b).ok())
                    {
                        anyos_std::env::set("HOME", home);
                    } else {
                        anyos_std::env::set("HOME", &alloc::format!("/Users/{}", username));
                    }
                }
                session_due = true;
                profile = process::Thread::spawn_with_stack(read_session, 512 * 1024, "compositor/profile").ok();
                if profile.is_none() {
                    read_session();
                }
            }
        }

        if session_due && profile.as_mut().is_none_or(|t| t.try_join().is_some()) {
            session_due = false;
            profile = None;
            acquire_lock();
            process::publish_desktop_session(true);
            // The desktop session starts with sequence one, even before the first copy.
            unsafe { desktop_ref() }.clipboard_sequence = 1;
            release_lock();
            // The scheduler inherits the logged-in identity and stops at logout.
            #[cfg(target_arch = "x86_64")]
            {
                disk::open(config::Program::new("/System/bin/wxe", "wxe --task-session"));
            }
        }
        if *login_pending {
            setup = Default::default();
        }
        disk::catch_up();
        service_tids.extend(disk::started());
        if let Some(tid) = disk::search() {
            acquire_lock();
            unsafe { desktop_ref() }.quick_search_started(tid);
            release_lock();
        }
        if !*init_pending && !*login_pending && !login_due && signed_in.is_none() && !session_due && !*dock_spawned && !login_failed
            && visit.is_none() && setup.finished(service_tids)
        {
            acquire_lock();
            let desktop = unsafe { desktop_ref() };
            desktop.on_process_exit(*login_tid);
            desktop.set_menubar_visible(true);
            desktop.compositor.damage_all();
            release_lock();
            signal_render();

            launch_sessionhost_async();

            disk::open(config::Program::new("/System/compositor/dock", ""));
            disk::open(config::Program::new("/System/Desktop", "Desktop"));
            for program in unsafe { core::mem::take(&mut *(&raw mut AUTOSTART)) } {
                disk::open(program);
            }
            // Only a fresh installation with explicit directory onboarding opts in.
            if process::getuid() == 0
                && anyos_std::fs::stat("/System/users/directory-setup", &mut [0; 7]) == 0
            {
                disk::open(config::Program::new("/Applications/Settings.app", "--directory-setup"));
            }
            *dock_spawned = true;
        }

        let pending = anyos_std::authorization::Prompt::pending();
        acquire_lock();
        // A question of the session waits until it is unlocked.
        let pending = pending.filter(|_| !unsafe { desktop_ref() }.locked());
        let changed = unsafe { desktop_ref() }.poll_authorization(pending);
        release_lock();
        if changed { signal_render(); }
        let event_count = ipc::input_poll(&mut events_buf) as usize;
        let poll_ms = sys::uptime_ms();
        let previous = last_input_poll.replace(poll_ms);
        if event_count > 0 {
            if let Some(prev) = previous {
                let gap = poll_ms.wrapping_sub(prev);
                if gap > 100 && last_gap_report.is_none_or(|t| poll_ms.wrapping_sub(t) >= 5000) {
                    last_gap_report = Some(poll_ms);
                    println!(
                        "[compositor/input] poll={}ms gap={}ms tail={}ms pre_wait={}ms wait={}ms post_wait={}ms",
                        poll_ms, gap, now_ms.wrapping_sub(prev), wait_start_ms.wrapping_sub(now_ms),
                        wait_elapsed_ms, poll_ms.wrapping_sub(wait_end_ms)
                    );
                }
            }
            mgmt_input += 1;
            if wait_elapsed_ms >= INPUT_WAIT_STALL_LOG_MS {
                println!(
                    "[compositor/input] wait {} ms before {} events timeout={}ms",
                    wait_elapsed_ms, event_count, timeout
                );
            }
            let process_start_ms = sys::uptime_ms();
            {
                acquire_lock();
                let desktop = unsafe { desktop_ref() };
                desktop.process_input(&events_buf, event_count);
                desktop.damage_cursor();
                desktop.compositor.prepare_flush();
                desktop.compositor.drain_gpu_cmds(&mut cursor_cmds);
                release_lock();
            }
            let process_elapsed_ms = sys::uptime_ms().wrapping_sub(process_start_ms);
            if process_elapsed_ms >= INPUT_PROCESS_STALL_LOG_MS {
                println!(
                    "[compositor/input] process {} events took {} ms",
                    event_count, process_elapsed_ms
                );
            }
            let submit_start_ms = sys::uptime_ms();
            crate::compositor::Compositor::submit_cmds(&cursor_cmds);
            let submit_elapsed_ms = sys::uptime_ms().wrapping_sub(submit_start_ms);
            if submit_elapsed_ms >= INPUT_SUBMIT_STALL_LOG_MS {
                println!(
                    "[compositor/input] submit after {} events took {} ms",
                    event_count, submit_elapsed_ms
                );
            }
            signal_render();
        }

        let had_ipc = handle_ipc_commands(compositor_channel, compositor_sub, &mut ipc_buf);
        let (had_sys, resume, ended) = handle_system_events(compositor_channel, sys_sub);
        resume_system = resume;
        // The kernel reports the end of a program once. A window can belong to
        // another of its threads, and until it is gone it takes the keys.
        let should_reap = ended || now_ms.wrapping_sub(last_reap_ms) >= REAP_INTERVAL_MS;
        let reaped_tids = if should_reap {
            last_reap_ms = now_ms;
            acquire_lock();
            let desktop = unsafe { desktop_ref() };
            let exited = desktop.reap_exited_processes();
            release_lock();
            exited
        } else {
            Vec::new()
        };

        if had_ipc {
            mgmt_ipc += 1;
        }
        if had_sys {
            mgmt_sys += 1;
        }
        if !reaped_tids.is_empty() {
            mgmt_sys += 1;
            for tid in &reaped_tids {
                emit_to_registered_apps(&[crate::ipc_protocol::EVT_WINDOW_CLOSED, *tid, 0, 0, 0]);
            }
        }
        if event_count == 0 && !had_ipc && !had_sys && reaped_tids.is_empty() {
            mgmt_idle += 1;
        }

        if had_ipc || had_sys || !reaped_tids.is_empty() {
            signal_render();
        }

        {
            let wallpaper_pending = {
                acquire_lock();
                let desktop = unsafe { desktop_ref() };
                let p = core::mem::take(&mut desktop.wallpaper_pending);
                release_lock();
                p
            };
            if wallpaper_pending {
                disk::refit_wallpaper();
            }
        }

        let had_work = event_count > 0 || had_ipc || had_sys || !reaped_tids.is_empty();
        if had_work {
            let ipc_events = {
                acquire_lock();
                let desktop = unsafe { desktop_ref() };
                let events = desktop.drain_ipc_events();
                release_lock();
                events
            };
            for (target_sub, evt) in &ipc_events {
                if let Some(target) = target_sub {
                    emit_to_target(*target, evt);
                }
            }
        }

        {
            acquire_lock();
            let desktop = unsafe { desktop_ref() };
            let wallpaper = desktop.wallpaper_to_save.take();
            // The visit that an application began goes on in its own session.
            desktop.logout_requested |= desktop.session && anyos_std::driver_visit::restarts().is_some();
            // Close under this lock: a picture that is shown before it was saved above.
            let logout = desktop.logout_requested && !session_due && signed_in.is_none() && {
                let since = *logout_since.get_or_insert(now_ms);
                disk::close() || now_ms.wrapping_sub(since) >= disk::PATIENCE_MS
            };
            if logout {
                desktop.logout_requested = false;
            }
            release_lock();

            if let Some(path) = wallpaper {
                if libconf_schema::profile("compositor")
                    .write_string("wallpaper", &path)
                    .is_err()
                {
                    println!("compositor: could not persist wallpaper via ConfD");
                }
            }

            if logout {
                logout_since = None;
                service_tids.extend(disk::leftovers());
                perform_logout(dock_spawned, service_tids);
                if process::getuid() != 0 {
                    // This process cannot become root again.
                    ipc::evt_chan_unsubscribe(compositor_channel, compositor_sub);
                    ipc::evt_sys_unsubscribe(sys_sub);
                    acquire_lock();
                    let desktop = unsafe { desktop_ref() };
                    let (x, y) = (desktop.mouse_x, desktop.mouse_y);
                    super::supervisor::sign_out(x, y);
                }
                disk::reopen();
                reset_sessionhost_tracking_after_logout();
                // The programs of the login screen ended with the session.
                before_login(&mut visit, &mut login_due, &mut login_programs);
            }
        }

        {
            acquire_lock();
            let desktop = unsafe { desktop_ref() };
            desktop.power_tick();
            let lock_changed = desktop.lock_tick();
            let mode = desktop.shutdown_mode;
            if mode != 0 {
                desktop.shutdown_mode = 0;
            }
            release_lock();
            if lock_changed {
                signal_render();
            }

            if mode != 0 {
                perform_shutdown(mode, service_tids);
            }
        }
    }
}

/// The user whose login is being saved
static SIGNED_IN_UID: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// Written by `read_login_programs`, taken by the loop after that thread has ended
static mut LOGIN_CONFIG: (Vec<config::Program>, Option<config::LoginScale>) = (Vec::new(), None);

/// Nobody is signed in: the login screen follows, or a visit for drivers.
fn before_login(visit: &mut Option<Visit>, due: &mut bool, programs: &mut Option<process::Thread>) {
    *visit = Visit::begin();
    acquire_lock();
    unsafe { desktop_ref() }.visit = visit.is_some();
    release_lock();
    if visit.is_none() {
        *due = true;
        *programs = start_login();
    }
}

/// Read which programs belong to the login screen, on a thread if possible
fn start_login() -> Option<process::Thread> {
    let thread = process::Thread::spawn_with_stack(read_login_programs, 256 * 1024, "compositor/login").ok();
    if thread.is_none() {
        read_login_programs();
    }
    thread
}

fn read_login_programs() {
    let programs = config::login_programs();
    let scale = if super::bootstrap::RETRY_SCALE.load(Ordering::Acquire) {
        config::LoginScale::read()
    } else {
        None
    };
    unsafe { *(&raw mut LOGIN_CONFIG) = (programs, scale) };
}

fn user_name(uid: u32, buf: &mut [u8; 32]) -> Option<&str> {
    let len = process::getusername(uid as u16, buf) as usize;
    buf.get(..len).and_then(|b| core::str::from_utf8(b).ok()).filter(|s| !s.is_empty())
}

fn save_last_login() {
    let uid = SIGNED_IN_UID.load(Ordering::Acquire);
    // Match the sign-in picker. A rescue visit must leave the previous
    // personal selection intact. Older installations can still offer root.
    if uid == 0 && anyos_std::users::administrator_exists() {
        return;
    }
    if let Some(name) = user_name(uid, &mut [0u8; 32]) {
        persist_last_login_user(name);
    }
}

fn persist_last_login_user(username: &str) {
    const LAST_USER: &str = "system/login/state/last_user";
    if username.is_empty() {
        return;
    }
    let mut client = match ConfClient::connect("compositor") {
        Ok(client) => client,
        Err(err) => {
            println!("compositor: ConfD unavailable for last login: {:?}", err);
            return;
        }
    };
    if let Err(err) = client.set(
        RegistryScope::System,
        LAST_USER,
        ConfValue::String(alloc::string::String::from(username)),
    ) {
        println!("compositor: could not save last login: {:?}", err);
    }
}

/// The card for programs that start to draw. The kernel keeps the desktop on the
/// card with the screen, and uses another one if this one is gone.
pub(crate) fn apply_graphics_card() {
    let wanted = libconf_schema::profile("compositor").read_i64("graphics_card").unwrap_or(0);
    libgpu::adapters::prefer(wanted as u64);
}

/// Use a language for the system menu and for every program started from now on.
pub(super) fn apply_language(lang: Option<&str>) {
    let lang = lang
        .filter(|v| anyos_std::i18n::LANG_CODES.contains(v))
        .unwrap_or("en");
    anyos_std::env::set("LANG", lang);
    acquire_lock();
    // Menus are drawn under the desktop lock, so no text is in use here.
    if anyos_std::i18n::lang() != lang {
        anyos_std::i18n::init();
        unsafe { desktop_ref() }.reload_menu_texts();
    }
    release_lock();
    anyos_std::i18n::announce(lang);
}

/// Written by `read_session`, taken by the loop after that thread has ended
static mut AUTOSTART: Vec<config::Program> = Vec::new();

/// Everything a session asks ConfD for, on a thread of its own
fn read_session() {
    load_profile(process::getuid());
    let programs = config::autostart();
    unsafe { *(&raw mut AUTOSTART) = programs };
}

/// Read the profile only after set_identity. Never wait for ConfD while
/// holding the desktop lock. Legacy files are read once per missing key.
fn load_profile(uid: u16) {
    use alloc::string::String;
    let profile = libconf_schema::profile("compositor");
    let _ = profile.register();
    super::ipc::apply_theme(config::profile_theme());
    config::select_input_profile(true);
    let migrate = |key: &str, legacy: &str| {
        profile.read_string(key).or_else(|| {
            let text = anyos_std::fs::read_to_string(legacy).ok()?;
            let value = if key == "wallpaper" {
                text.lines().find_map(|line| {
                    let (owner, path) = line.split_once(':')?;
                    (owner.parse::<u16>().ok() == Some(uid)).then_some(path.trim())
                })?
            } else {
                text.trim()
            };
            if value.is_empty() {
                return None;
            }
            let _ = profile.write_string(key, value);
            Some(String::from(value))
        })
    };
    let lang = migrate("language", "/System/settings/language.conf");
    apply_language(lang.as_deref());
    apply_graphics_card();
    let _ = migrate("accent", "/System/compositor/themes/current_style");
    let motion = profile.read_i64("motion_mode").unwrap_or(0).clamp(0, 2) as u32;
    let glass_mode = profile.read_i64("glassy_mode").unwrap_or(0).clamp(0, 2) as u32;
    let blur = profile.read_i64("glassy_blur").unwrap_or(25).clamp(10, 60) as u32;
    let path = migrate("wallpaper", "/System/users/wallpapers");
    let path = path.as_deref().unwrap_or(wallpaper::DEFAULT);
    acquire_lock();
    let desktop = unsafe { desktop_ref() };
    desktop.frame_budget.set_mode(motion);
    desktop.compositor.glass.refresh_ui_hints();
    desktop.refresh_cursor_size();
    desktop.compositor.glass.set_motion(desktop.frame_budget.controls_enabled());
    desktop.compositor.set_glass_policy(Some(glass_mode), Some(blur));
    release_lock();
    disk::saved_wallpaper(path);
}
