//! rustc --edition 2021 --test tests/service_recovery.rs -o /tmp/service_recovery
#[path = "../libs/stdlib/src/log.rs"]
mod log;
#[path = "../system/svc/src/retry.rs"]
mod retry;

#[test]
fn crash_loop_stops_until_a_stable_ready_interval() {
    assert_eq!(
        (0..5).map(retry::delay).collect::<Vec<_>>(),
        [Some(1000), Some(2000), Some(4000), None, None]
    );
    assert_eq!(retry::consecutive(3, false, 0, 60_000), 3);
    assert_eq!(retry::consecutive(3, true, 0, 59_999), 3);
    assert_eq!(retry::consecutive(3, true, u32::MAX - 10, 59_989), 0);
}

#[test]
fn suspended_ambiguous_or_incomplete_snapshots_never_allow_restart() {
    let mut snapshot = [0; 160];
    assert_eq!(retry::logger_tid(&snapshot, 1), Some(0));
    assert_eq!(retry::logger_tid(&snapshot, 0), None);
    assert_eq!(retry::logger_tid(&snapshot, 3), None);
    assert_eq!(retry::logger_tid(&snapshot, u32::MAX as usize), None);
    assert_eq!(retry::logger_tid(&[0; 600 * 80], 600), Some(0));
    snapshot[0] = 17;
    snapshot[5] = 4;
    snapshot[8..12].copy_from_slice(b"logd");
    assert_eq!(retry::logger_tid(&snapshot, 2), Some(17));
    snapshot.copy_within(..80, 80);
    snapshot[80] = 22;
    assert_eq!(retry::logger_tid(&snapshot, 2), None);
    snapshot[87] = 1;
    assert_eq!(retry::logger_tid(&snapshot, 2), Some(17));
    snapshot[56] = 7;
    assert_eq!(retry::logger_tid(&snapshot, 2), None);
}

mod process {
    pub fn getargs(buf: &mut [u8]) -> usize {
        buf[..8].copy_from_slice(b"/bin/app");
        8
    }
}

mod ipc {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    use std::sync::Mutex;
    pub static PIPE: AtomicU32 = AtomicU32::new(0);
    pub static WRITES: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    pub fn pipe_open(name: &str) -> u32 {
        assert_eq!(name, "log");
        PIPE.load(Relaxed)
    }
    pub fn pipe_write(pipe: u32, buf: &[u8]) -> u32 {
        WRITES.lock().unwrap().push(pipe);
        assert_eq!(buf, b"INFO|app|record\n");
        if pipe == 8 {
            return 0;
        }
        if pipe != PIPE.load(Relaxed) {
            u32::MAX
        } else {
            buf.len() as u32
        }
    }
}

#[test]
fn long_lived_client_follows_replaced_pipe_and_does_not_retry_backpressure() {
    use std::sync::atomic::Ordering::Relaxed;
    for id in [0, 4, 6, 8, 8] {
        ipc::PIPE.store(id, Relaxed);
        log::log_msg(log::LEVEL_INFO, format_args!("record"));
    }
    assert_eq!(*ipc::WRITES.lock().unwrap(), [4, 4, 6, 6, 8, 8]);
}
