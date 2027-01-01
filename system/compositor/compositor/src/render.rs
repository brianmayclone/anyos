//! Render thread and shared Desktop state management.
//!
//! The Desktop is allocated once on the heap and accessed via a raw pointer
//! behind a simple spinlock. The management thread (main) and render thread
//! share access through acquire_lock/release_lock.
//!
//! Rendering is event-driven: the render thread sleeps until signaled that
//! new work is available (damage, input, animations). This mirrors how
//! macOS (CVDisplayLink) and Windows (DWM) compositors work — render only
//! when there's something to display, not on a blind timer.

use anyos_std::{ipc, println};
use anyos_std::process;
use anyos_std::sys;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::desktop::Desktop;

#[cfg(feature = "desktop-proof")]
mod timing;

// ── Shared State ─────────────────────────────────────────────────────────────

/// Spinlock protecting access to the Desktop.
static DESKTOP_LOCK: AtomicBool = AtomicBool::new(false);

/// Raw pointer to the heap-allocated Desktop (set once during init, never freed).
static mut DESKTOP_PTR: *mut Desktop = core::ptr::null_mut();

/// Signal flag: set by management thread when new damage is available.
/// The render thread checks this to decide whether to compose or sleep.
static RENDER_NEEDED: AtomicBool = AtomicBool::new(true);
static SLEEPING_RENDERER: AtomicU32 = AtomicU32::new(0);

/// Event channel ID for sending frame ACKs directly from the render thread.
/// Set once during init by the management thread, never changed.
static mut COMPOSITOR_CHANNEL: u32 = 0;

pub fn acquire_lock() {
    // Give the rendering thread a chance to release the lock on a
    // single CPU or under heavy scheduling pressure.
    while !try_lock() {
        for _ in 0..64 {
            if !DESKTOP_LOCK.load(Ordering::Relaxed) {
                break;
            }
            core::hint::spin_loop();
        }
        if DESKTOP_LOCK.load(Ordering::Relaxed) {
            process::yield_cpu();
        }
    }
}

/// Try to acquire the lock without blocking. Returns true if acquired.
pub fn try_lock() -> bool {
    DESKTOP_LOCK
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_ok()
}

pub fn release_lock() {
    DESKTOP_LOCK.store(false, Ordering::Release);
}

/// Get a mutable reference to the Desktop. Caller MUST hold DESKTOP_LOCK.
pub unsafe fn desktop_ref() -> &'static mut Desktop {
    &mut *DESKTOP_PTR
}

/// Store the Desktop pointer for shared access. Called once during init.
pub unsafe fn set_desktop_ptr(ptr: *mut Desktop) {
    DESKTOP_PTR = ptr;
}

/// Store the compositor event channel ID so the render thread can emit frame ACKs.
pub unsafe fn set_compositor_channel(ch: u32) {
    COMPOSITOR_CHANNEL = ch;
}

/// Signal the render thread that new work is available (damage, input, etc.).
/// Called by the management thread after processing events or IPC commands.
pub fn signal_render() {
    RENDER_NEEDED.store(true, Ordering::SeqCst);
    let channel = SLEEPING_RENDERER.swap(0, Ordering::SeqCst);
    if channel != 0 {
        ipc::evt_chan_emit(channel, &[1, 0, 0, 0, 0]);
    }
}

// ── Render Thread ────────────────────────────────────────────────────────────

/// Render thread entry point — event-driven compositing at up to ~60 Hz.
///
/// Instead of polling at a fixed 16ms interval, the render thread:
/// 1. Checks if new work was signaled (RENDER_NEEDED flag)
/// 2. If yes: compose and pace to 60fps
/// 3. If no: block until signaled or the next clock check
///
/// The clock is checked during idle at ~1Hz. If the minute changed,
/// `signal_render()` triggers a compose for just the clock region — no
/// forced periodic compositing needed.
///
/// Animations and clock are ticked here (not in the management thread) so they
/// stay smooth even when the management thread is busy with IPC / shm_map.
///
/// CRITICAL: Uses try_lock() — NEVER blocks on the management thread.
pub fn render_thread_entry() {
    println!("compositor: render thread running");
    let wake_channel = ipc::evt_chan_create("compositor.render");
    let wake_sub = ipc::evt_chan_subscribe(wake_channel, 1);
    let mut gpu_cmds = anyos_std::Vec::with_capacity(32);
    let mut frame_acks = anyos_std::Vec::new();
    let mut last_clock_check: u32 = 0;
    let mut previous_frame = None;
    #[cfg(feature = "desktop-proof")]
    let mut times = timing::Frames::default();

    // ── Debug stats (reset every 5 seconds) ──
    let mut stat_wakeups: u32 = 0; // times work_available was true
    let mut stat_damage: u32 = 0; // times compose() had actual damage
    let mut stat_animations: u32 = 0; // times has_animations was true
    let mut stat_no_damage: u32 = 0; // times compose() had NO damage
    let mut stat_lock_fail: u32 = 0; // times try_lock() failed
    let mut stat_idle_loops: u32 = 0; // times we entered idle branch
    let mut stat_last_report: u32 = sys::uptime_ms();

    loop {
        // ── Periodic stats dump (every 30 seconds) ──
        let now_ms = sys::uptime_ms();
        if now_ms.wrapping_sub(stat_last_report) >= 30000 {
            println!(
                "GPU-STATS: wake={} dmg={} anim={} no_dmg={} lock_fail={} idle={}",
                stat_wakeups,
                stat_damage,
                stat_animations,
                stat_no_damage,
                stat_lock_fail,
                stat_idle_loops
            );
            #[cfg(feature = "desktop-proof")]
            times.report();
            #[cfg(feature = "desktop-proof")]
            crate::compositor::cost::report();
            stat_wakeups = 0;
            stat_damage = 0;
            stat_animations = 0;
            stat_no_damage = 0;
            stat_lock_fail = 0;
            stat_idle_loops = 0;
            stat_last_report = now_ms;
        }

        // Check if the management thread signaled new work
        let work_available = RENDER_NEEDED.swap(false, Ordering::Acquire);

        if work_available {
            stat_wakeups += 1;
            let t0 = sys::uptime_ms();

            if try_lock() {
                crate::desktop::theme::refresh_theme_cache();
                crate::desktop::theme::refresh_scale_cache();
                let desktop = unsafe { desktop_ref() };
                // Tick animations + clock before compositing so updated state is
                // reflected in the same frame — no extra lock round-trip needed.
                if let Some((gpu_us, frame_ms, transformed)) = previous_frame.take() {
                    desktop.frame_budget.sample(gpu_us, frame_ms, transformed);
                }
                desktop.compositor.glass.set_motion(desktop.frame_budget.controls_enabled());
                let has_animations = desktop.tick_transition() | desktop.tick_animations();
                desktop.follow_embedded();
                desktop.raise_authorization();
                desktop.update_clock();
                // The wallpaper is not loaded here. That takes long, and all input would wait for
                // the lock meanwhile. `app::disk` does it.

                // Composite frame.  GPU commands are sfenced but NOT submitted yet —
                // compose_deferred() leaves them in compositor.gpu_cmds so we can drain
                // them and submit outside the lock (see below).
                let frame = desktop.compose_deferred();
                let had_damage = frame == Some(true);
                // Even with no further input, poll the outstanding worker at
                // normal frame cadence. Sleeping happens after release_lock.
                let retry = frame.is_none();
                let gpu_us = desktop.compositor.gpu_frame_us();
                #[cfg(feature = "desktop-proof")]
                let composition = desktop.compositor.card_switched().then(|| desktop.compositor.card_composed());
                let transformed = desktop.transforming();

                // ── Drain under lock ────────────────────────────────────────────────
                // Extract GPU commands and frame ACKs while we still hold the lock.
                // Both must be drained atomically so the management thread cannot
                // interleave partial state between the drain and the lock release.
                let channel = unsafe { COMPOSITOR_CHANNEL };

                desktop.compositor.drain_gpu_cmds(&mut gpu_cmds);
                if channel != 0 {
                    core::mem::swap(&mut frame_acks, &mut desktop.frame_ack_queue);
                } else {
                    desktop.frame_ack_queue.clear();
                }

                release_lock();

                // ── Submit outside lock ─────────────────────────────────────────────
                // ipc::gpu_command() may block if the VirtIO GPU ring is full.
                // evt_chan_emit_to() may block if an app's event queue is full (slow app).
                // Both calls are now outside the lock: the management thread is free to
                // process input and IPC commands while we wait on the kernel.
                #[cfg(feature = "desktop-proof")]
                let publish = crate::compositor::cost::PUBLISH_MS.start();
                crate::compositor::Compositor::submit_cmds(&gpu_cmds);
                if had_damage {
                    process::publish_desktop_frame();
                }

                #[cfg(feature = "desktop-proof")]
                drop(publish);
                // VSync callback — notify apps that their frame is on screen.
                for (target, window_id) in frame_acks.drain(..) {
                    anyos_std::ipc::evt_chan_emit_to(
                        target.channel_id,
                        target.sub_id,
                        &[crate::ipc_protocol::EVT_FRAME_ACK, window_id, 0, 0, 0],
                    );
                }

                if has_animations {
                    stat_animations += 1;
                }
                if had_damage {
                    stat_damage += 1;
                } else {
                    stat_no_damage += 1;
                }

                // If animations are still active, keep rendering next frame
                if has_animations || retry {
                    RENDER_NEEDED.store(true, Ordering::Release);
                }

                // Frame pacing: only sleep when actual pixels were composited.
                // If compose() had no damage, the cycle was nearly free — skip
                // the 16ms sleep so the render thread returns to idle quickly.
                if had_damage || has_animations || retry {
                    let elapsed = sys::uptime_ms().wrapping_sub(t0);
                    #[cfg(feature = "desktop-proof")]
                    times.record(t0, elapsed, frame, composition);
                    if had_damage {
                        previous_frame = Some((gpu_us, elapsed, transformed));
                    }
                    let target = 16u32;
                    // Leave 2ms headroom — sleep() has scheduler overhead (~1-2ms),
                    // so sleeping the full remaining time often overshoots the target.
                    if elapsed + 2 < target {
                        process::sleep(target - elapsed - 2);
                    }
                }
            } else {
                stat_lock_fail += 1;
                // Lock contended — management thread is doing work.
                // Sleep briefly and retry. Previous frame stays on screen.
                process::sleep(1);
                RENDER_NEEDED.store(true, Ordering::Release);
                continue;
            }
        } else {
            stat_idle_loops += 1;
            // Publish intent to sleep, then recheck the flag. A signal
            // either prevents the wait or queues an event before blocking.
            // Only the first signal for this sleep needs a syscall.
            if wake_channel != 0 && wake_sub != 0 {
                SLEEPING_RENDERER.store(wake_channel, Ordering::SeqCst);
                if !RENDER_NEEDED.load(Ordering::SeqCst) {
                    let elapsed = sys::uptime_ms().wrapping_sub(last_clock_check);
                    ipc::evt_chan_wait(wake_channel, wake_sub, 1000u32.saturating_sub(elapsed).max(1));
                }
                SLEEPING_RENDERER.store(0, Ordering::SeqCst);
                ipc::evt_chan_poll(wake_channel, wake_sub, &mut [0; 5]);
            } else {
                process::sleep(8);
            }

            // Check clock at ~1Hz during idle (cheap: just read time + compare minute).
            // If the minute changed, signal_render() triggers a compose for the clock.
            let now = sys::uptime_ms();
            if now.wrapping_sub(last_clock_check) >= 1000 {
                last_clock_check = now;
                if try_lock() {
                    let desktop = unsafe { desktop_ref() };
                    let clock_changed = desktop.update_clock();
                    release_lock();
                    if clock_changed {
                        signal_render();
                    }
                }
            }
        }
    }
}
