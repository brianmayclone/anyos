//! Compositor runtime orchestration.

mod bootstrap;
mod ipc;
mod management;
mod new_devices;
mod session;
mod shutdown;
mod supervisor;
mod system_events;

pub fn run() {
    match supervisor::start() {
        Some(start) => bootstrap::run(start),
        None => supervisor::watch(),
    }
}
