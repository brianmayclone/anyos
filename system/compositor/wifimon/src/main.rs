#![no_std]
#![no_main]

//! Compatibility launcher. Network profiles and the Wi-Fi menu belong to
//! the session's single netmon process, which also handles Ethernet.
anyos_std::entry!(main);

fn main() {
    use anyos_std::ipc;
    let channel = ipc::evt_chan_create("netmon.show");
    if channel != 0 && channel != u32::MAX {
        ipc::evt_chan_emit(channel, &[1, 0, 0, 0, 0]);
    }
}
