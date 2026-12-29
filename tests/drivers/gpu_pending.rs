//! rustc --edition 2021 --test tests/drivers/gpu_pending.rs
#[path = "../../kernel/src/drivers/gpu/spare/transition.rs"]
mod transition;

#[test]
fn pcie_status_after_dma_shutdown_controls_sleep_and_recovery() {
    use std::cell::Cell;
    const ID: u32 = 0x1436_10de;
    const PM: u8 = 0x50;
    const PCIE: u32 = 0x0002_0010;
    const PENDING: u32 = 1 << 21;
    const STOP: (u8, u32) = (4, 2);
    const RESTORE: (u8, u32) = (4, 6);
    const SLEEP: (u8, u32) = (0x54, 3);

    // The initial PCIe scan was clear. Change registers only at the last
    // check before D3hot, and optionally replace the device on recovery.
    let cases: &[(Option<u32>, Option<u32>, u32, Option<u32>, &[(u8, u32)])] = &[
        (Some(PCIE), Some(0), ID, Some(0), &[STOP, SLEEP][..]),
        (Some(PCIE), Some(PENDING), ID, Some(0), &[STOP, RESTORE]),
        (Some(PCIE), Some(PENDING), ID, Some(1), &[STOP]),
        (Some(PCIE), Some(PENDING), ID, Some(3), &[STOP]),
        (Some(PCIE), Some(PENDING), ID, Some(0xffff), &[STOP]),
        (Some(PCIE), Some(PENDING), ID, None, &[STOP]),
        (Some(PCIE), Some(PENDING), ID ^ 0x10000, Some(0), &[STOP]),
        (Some(PCIE), None, ID, Some(0), &[STOP]),
        (Some(PCIE), Some(u32::MAX), ID, Some(0), &[STOP]),
        (Some(PCIE), Some(0xffff_0000), ID, Some(0), &[STOP]),
        (None, Some(0), ID, Some(0), &[STOP]),
        (Some(u32::MAX), Some(0), ID, Some(0), &[STOP]),
        (Some(0x0001_0010), Some(0), ID, Some(0), &[STOP]),
    ];
    for &(header, status, recovery_id, recovery_power, expected) in cases {
        let mut command = 6;
        let mut quiet = false;
        let mut power_checked = false;
        let mut header_checked = false;
        let mut status_checked = false;
        let mut d0_confirmed = false;
        let mut writes = Vec::new();
        let requested = Cell::new(false);
        let waited = Cell::new(false);
        let result = transition::sleep(
            ID,
            PM,
            Some((0x60, PCIE)),
            |at, width, value| {
                if let Some(v) = value {
                    writes.push((at, v));
                }
                match (at, width, value) {
                    (0, 4, None) => Some(if status_checked { recovery_id } else { ID }),
                    (PM, 4, None) => Some(0x0003_6001),
                    (4, 2, None) => {
                        quiet = command == 2;
                        Some(command)
                    }
                    (4, 2, Some(v)) => {
                        if v & 4 != 0 {
                            assert!(d0_confirmed);
                            assert_eq!(recovery_id, ID);
                        }
                        command = v;
                        Some(0)
                    }
                    (0x54, 2, None) if waited.get() => Some(3),
                    (0x54, 2, None) if status_checked => {
                        d0_confirmed = recovery_power == Some(0);
                        recovery_power
                    }
                    (0x54, 2, None) => {
                        power_checked = quiet;
                        Some(0)
                    }
                    (0x60, 4, None) => {
                        assert!(power_checked);
                        header_checked = true;
                        header
                    }
                    (0x68, 4, None) => {
                        assert!(header_checked);
                        status_checked = true;
                        status
                    }
                    (0x54, 2, Some(3)) => {
                        assert!(status_checked);
                        requested.set(true);
                        Some(0)
                    }
                    other => panic!("unexpected PCI access {other:?}"),
                }
            },
            || {
                assert!(requested.get());
                waited.set(true);
            },
        );
        assert!(header_checked);
        assert_eq!(writes, expected, "header {header:?}, status {status:?}");
        assert_eq!(waited.get(), expected.contains(&SLEEP));
        assert_eq!(result.is_ok(), expected.contains(&SLEEP));
    }
}
