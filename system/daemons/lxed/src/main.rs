#![no_std]
#![no_main]

mod android;
mod protocol;
mod service;
mod state;
mod threads;

use anyos_std::{println, process};
use libsvc::ServiceLifecycle;

use protocol::{create_or_open_pipe, handle_requests};
use service::PublishedDetails;
use state::RuntimeState;

anyos_std::entry!(main);

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = process::args(&mut args_buf);
    if raw.contains("--help") {
        println!("lxed - LXE runtime daemon\n\nUsage: lxed");
        return;
    }

    // Whoever starts lxed can be in a folder that lxed waits for.
    anyos_std::fs::chdir("/");

    let mut lifecycle = ServiceLifecycle::connect("lxed").ok();
    if let Some(lifecycle) = lifecycle.as_mut() {
        let _ = lifecycle.notify_starting();
        let _ = lifecycle.set_health("starting");
    }

    let (pipe_id, first_start) = match create_or_open_pipe() {
        Some(pipe) => pipe,
        None => {
            println!("lxed: failed to create control pipe");
            if let Some(lifecycle) = lifecycle.as_mut() {
                let _ = lifecycle.notify_failed("pipe_create_failed");
            }
            return;
        }
    };

    let mut runtime = RuntimeState::new();
    let mut moving = false;
    if first_start {
        // First of all, so that nobody gets into the folder any more.
        moving = liblxecore::homes::administrator::begin(&runtime.config);
        // Requests wait in the pipe meanwhile.
        liblxecore::runtime::forget_last_run(&runtime.config);
    }
    runtime.prepare();
    runtime.publish_installation();
    let mut details = PublishedDetails::default();
    details.publish(&mut lifecycle, &runtime);

    println!(
        "lxed: ready root={} rootfs={}",
        runtime.config.root, runtime.config.rootfs
    );
    if let Some(lifecycle) = lifecycle.as_mut() {
        let _ = lifecycle.notify_ready();
        let _ = lifecycle.set_health("ready");
    }

    android::start();

    // Dropping the handle would wait for the thread.
    let _cleaning = first_start.then(|| process::Thread::spawn_with_stack(clean_up, 1 << 20, "lxed-cleanup"));

    let _moving = moving.then(|| process::Thread::spawn_with_stack(finish_move, 1 << 20, "lxed-home"));

    let mut buf = [0u8; 1024];
    let mut rounds = 0u32;
    loop {
        if handle_requests(&mut runtime, pipe_id, &mut buf) {
            details.publish(&mut lifecycle, &runtime);
        }
        rounds = (rounds + 1) % 40;
        if rounds == 0 {
            runtime.tick();
        }
        process::sleep(25);
    }
}

fn finish_move() {
    liblxecore::homes::administrator::finish(&liblxecore::config::LxeConfig::load());
}

fn clean_up() {
    liblxecore::runtime::delete_last_run(&liblxecore::config::LxeConfig::load());
}
