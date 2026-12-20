//! Host regression for the fixed Venus verification stream.
//! rustc --edition 2021 --test tests/graphics/venus_queue.rs -o /tmp/venus-queue
#[macro_export]
macro_rules! serial_verbose_println {
    ($($arg:tt)*) => { let _ = format_args!($($arg)*); };
}

struct Probe;

#[path = "../../kernel/src/drivers/gpu/virtio_gpu/venus/queue.rs"]
mod queue;

fn simulate(mut alter: impl FnMut(&[u32], &mut [u32; 40])) -> bool {
    let mut submitted = false;
    let mut retired = false;
    let mut send = |cmd: &[u32]| {
        let mut reply = [0; 40];
        match cmd[0] {
            7 => reply[..9].copy_from_slice(&[7, 1, 0, 1, 1, 0, 1, 1, 64]),
            11 | 35 | 47 | 85 | 88 => {
                reply[..6].copy_from_slice(&[cmd[0], 0, 1, 0, cmd[cmd.len() - 2], 0])
            }
            155 => reply[..5].copy_from_slice(&[155, 1, 0, 19, 0]),
            38 => reply[..2].copy_from_slice(&[38, (!submitted) as u32]),
            90 => reply[0] = 90,
            129 => {
                assert_eq!((cmd[8], cmd[16], cmd[24]), (130, 130, 91));
                reply[0] = 91;
            }
            18 => {
                assert!(!submitted);
                submitted = true;
                reply[0] = 18;
            }
            49 => reply[..12].copy_from_slice(&[49, 0, 32, 0, 7, 0, 1, 0, 42, 0, 1, 0]),
            86 => retired = true,
            _ => panic!("unexpected command"),
        }
        alter(cmd, &mut reply);
        Some(reply)
    };
    Probe::queue_test(&mut send, 2).is_some() && retired
}

#[test]
fn timestamps_and_fence() {
    assert!(simulate(|_, _| {}));
}

#[test]
fn reject_invalid_family_counts_and_missing_timestamp_support() {
    for (field, value) in [(3, u32::MAX), (4, 0), (6, 0), (7, 0), (8, 0)] {
        assert!(!simulate(|cmd, reply| if cmd[0] == 7 {
            reply[field] = value;
        }));
    }
}

#[test]
fn require_device_queue_and_fence_success() {
    for command in [11, 155, 35, 38, 47, 85, 88, 90, 129, 18, 49] {
        assert!(!simulate(|cmd, reply| if cmd[0] == command {
            reply[1] = u32::MAX;
        }));
    }
}

#[test]
fn reject_failed_fence_progress() {
    for state in [0, 1] {
        assert!(!simulate(|cmd, reply| if cmd[0] == 38 {
            reply[1] = state;
        }));
    }
}

#[test]
fn require_both_available_results_and_exact_byte_count() {
    for field in [2, 6, 10] {
        assert!(!simulate(|cmd, reply| if cmd[0] == 49 {
            reply[field] = 0;
        }));
    }
}
