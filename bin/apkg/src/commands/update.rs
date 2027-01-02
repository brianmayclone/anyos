//! Request an update from the single system catalog writer.
use anyos_std::{ipc, println, process, sys::uptime_ms};
use libinstall::repository::{CHANNEL, REFRESH, RESULT, TIMEOUT_MS};

pub fn run() {
    let channel = ipc::evt_chan_create(CHANNEL);
    let id = ipc::evt_chan_subscribe(channel, 0);
    let start = uptime_ms();
    let mut success = false;
    if id != u32::MAX {
        ipc::evt_chan_emit(channel, &[REFRESH, id, start, 0, 0]);
        let mut reply = [0; 5];
        loop {
            let elapsed = uptime_ms().wrapping_sub(start);
            if elapsed >= TIMEOUT_MS {
                break;
            }
            if !ipc::evt_chan_poll(channel, id, &mut reply) {
                ipc::evt_chan_wait(channel, id, TIMEOUT_MS - elapsed);
            } else if reply[..3] == [RESULT, id, start] {
                // Advisory only. Installation always reads the system catalog.
                success = reply[3] == 1;
                break;
            }
        }
        ipc::evt_chan_unsubscribe(channel, id);
    }
    if !success {
        println!("apkg: failed to refresh package index");
        process::exit(1);
    }
    println!("Package index updated successfully.");
}
