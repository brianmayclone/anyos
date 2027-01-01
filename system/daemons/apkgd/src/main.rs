#![no_std]
#![no_main]

mod fetch;
mod storage;

use anyos_std::{ipc, println, process, sys::uptime_ms, timezone};
use libinstall::{
    catalog,
    repository::{self, ARCH, CHANNEL, REFRESH, RESULT, TIMEOUT_MS},
};
use libsvc::ServiceLifecycle;

anyos_std::entry!(main);

fn refresh(start: u32) -> Option<()> {
    let source = storage::source()?;
    let (current, published) = repository::load().ok()?;
    let bytes = fetch::fetch(&source)?;
    let now = timezone::now_utc().max(0) as u64;
    if !catalog::acceptable(current.as_bytes(), &bytes, ARCH, now)
        || uptime_ms().wrapping_sub(start) >= TIMEOUT_MS
    {
        return None;
    }
    if !published || current.as_bytes() != bytes {
        storage::publish(&bytes, start)?;
    }
    Some(())
}

fn main() {
    if process::getuid() != 0
        || !storage::prepare()
        || !libinstall::locks::prepare()
        || !process::give_up_administrator()
    {
        println!("apkgd: cannot prepare catalog directory");
        return;
    }
    let Ok(_writer) = libinstall::locks::acquire(libinstall::locks::WRITER) else {
        println!("apkgd: cannot acquire writer lock");
        return;
    };
    let channel = ipc::evt_chan_create(CHANNEL);
    let id = ipc::evt_chan_subscribe(channel, 0);
    if id == u32::MAX {
        return;
    }
    let mut lifecycle = ServiceLifecycle::connect("apkgd").ok();
    if let Some(service) = lifecycle.as_mut() {
        let _ = service.notify_ready();
    }
    println!("apkgd: ready");
    // Requests received during the fetch queue on the subscription. All
    // receive the same result, without waiting for a client to read it.
    let mut last = None;
    let mut event = [0; 5];
    loop {
        if !ipc::evt_chan_poll(channel, id, &mut event) {
            ipc::evt_chan_wait(channel, id, 1000);
            continue;
        }
        let [REFRESH, client, token, 0, 0] = event else {
            continue;
        };
        let now = uptime_ms();
        let ok = match last {
            Some((at, ok)) if now.wrapping_sub(at) < if ok { 60_000 } else { 10_000 } => ok,
            _ => {
                let ok = refresh(now).is_some();
                last = Some((uptime_ms(), ok));
                ok
            }
        };
        ipc::evt_chan_emit_to(channel, client, &[RESULT, client, token, ok as u32, 0]);
    }
}
