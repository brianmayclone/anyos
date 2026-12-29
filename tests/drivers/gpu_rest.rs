//! rustc --edition 2021 --test tests/drivers/gpu_rest.rs
#[path = "../../kernel/src/drivers/gpu/spare/transition.rs"]
mod transition;

use std::cell::Cell;

const ID: u32 = 0x1436_10de;
const PM: u8 = 0x50;
const CSR: u8 = PM + 4;
const COMMAND: u32 = 0x407;
const STOPPED: u32 = COMMAND & !4;

/// A posted command write can succeed at the port but leave DMA enabled.
/// The PMCSR read after the delay is independent of the requested state.
fn exercise(stuck_dma: bool, final_state: Option<u32>, final_id: u32, expected: &[(u8, u32)]) {
    let waited = Cell::new(false);
    let requested = Cell::new(false);
    let mut command = COMMAND;
    let mut stopped = false;
    let mut observed = None;
    let mut writes = Vec::new();
    let result = transition::sleep(
        ID,
        PM,
        None,
        |at, width, value| {
            if let Some(v) = value {
                assert_eq!(width, 2);
                writes.push((at, v));
            }
            match (at, width, value) {
                (0, 4, None) => Some(if waited.get() { final_id } else { ID }),
                (PM, 4, None) => Some(0x0003_0001),
                (4, 2, None) => {
                    stopped = command == STOPPED;
                    Some(command)
                }
                (4, 2, Some(v)) => {
                    if v & 4 != 0 {
                        assert_eq!(observed, Some(0), "DMA restored without confirmed D0");
                        assert_eq!(final_id, ID);
                    }
                    if !stuck_dma {
                        command = v;
                    }
                    Some(0)
                }
                (CSR, 2, None) if waited.get() => {
                    observed = final_state;
                    observed
                }
                (CSR, 2, None) => Some(0),
                (CSR, 2, Some(3)) => {
                    assert!(stopped, "D3hot before bus master disable readback");
                    requested.set(true);
                    Some(0)
                }
                access => panic!("unexpected PCI access {access:?}"),
            }
        },
        || {
            assert!(requested.get());
            waited.set(true);
        },
    );
    assert_eq!(writes, expected);
    assert_eq!(waited.get(), requested.get());
    if !stuck_dma && final_id == ID {
        assert_eq!(observed, final_state);
    }
    assert_eq!(
        result.is_ok(),
        !stuck_dma && final_state == Some(3) && final_id == ID
    );
}

#[test]
fn d3hot_requires_stopped_dma_and_readback() {
    exercise(false, Some(3), ID, &[(4, STOPPED), (CSR, 3)]);
    exercise(true, Some(3), ID, &[(4, STOPPED)]);
}

#[test]
fn ignored_sleep_restores_command_only_in_d0() {
    exercise(false, Some(0), ID, &[(4, STOPPED), (CSR, 3), (4, COMMAND)]);
    for state in [1, 2] {
        exercise(false, Some(state), ID, &[(4, STOPPED), (CSR, 3)]);
    }
}

#[test]
fn missing_pmcsr_is_never_d3hot_and_never_rearms_dma() {
    for state in [Some(0xffff), None] {
        exercise(false, state, ID, &[(4, STOPPED), (CSR, 3)]);
    }
}

#[test]
fn lost_or_replaced_card_does_not_inherit_bus_mastering() {
    for id in [u32::MAX, ID ^ 0x10000] {
        exercise(false, Some(0), id, &[(4, STOPPED), (CSR, 3)]);
    }
}

#[test]
fn invalid_pm_header_offsets_never_write() {
    for offset in [0, 0x3c, 0x41, 0x52, 0xfc, 0xff] {
        let result = transition::sleep(
            ID,
            offset,
            None,
            |at, _, value| {
                assert!(value.is_none(), "write for offset {offset:#x}");
                Some(if at == 0 { ID } else { 0x0003_0001 })
            },
            || panic!("wait for offset {offset:#x}"),
        );
        assert!(result.is_err());
    }
}

#[test]
fn pending_wake_does_not_get_acknowledged() {
    for late in [true, false] {
        let mut command = COMMAND;
        let mut reads = 0;
        let mut writes = Vec::new();
        let mut waited = false;
        let result = transition::sleep(
            ID,
            PM,
            None,
            |at, width, value| match (at, width, value) {
                (0, 4, None) => Some(ID),
                (PM, 4, None) => Some(0x0003_0001),
                (4, 2, None) => Some(command),
                (4, 2, Some(v)) => {
                    command = v;
                    Some(0)
                }
                (CSR, 2, None) => {
                    reads += 1;
                    Some(if late && reads == 1 {
                        0x0200
                    } else if writes.is_empty() {
                        0x8200
                    } else {
                        0x8203
                    })
                }
                (CSR, 2, Some(v)) => {
                    writes.push(v);
                    Some(0)
                }
                a => panic!("unexpected access {a:?}"),
            },
            || waited = true,
        );
        if late {
            assert!(result.is_err() && !waited && writes.is_empty());
            assert_eq!(command, COMMAND);
        } else {
            assert!(result.is_ok() && waited);
            assert_eq!(writes, [0x0203]);
            assert_eq!(command, STOPPED);
        }
    }
}

#[test]
fn missing_registers_or_failed_writes_cannot_report_success() {
    let run = |fail: usize| {
        let mut op = 0;
        let mut failed_write = false;
        let mut recovered_d0 = false;
        let mut command = COMMAND;
        let mut csr = 0;
        let result = transition::sleep(
            ID,
            PM,
            None,
            |at, width, value| {
                op += 1;
                if op == fail {
                    failed_write = at == CSR && value == Some(3);
                    return None;
                }
                match (at, width, value) {
                    (0, 4, None) => Some(ID),
                    (PM, 4, None) => Some(0x0003_0001),
                    (4, 2, None) => Some(command),
                    (4, 2, Some(v)) => {
                        if v & 4 != 0 {
                            assert!(
                                failed_write && recovered_d0,
                                "unsafe restore at fault {fail}"
                            );
                        }
                        command = v;
                        Some(0)
                    }
                    (CSR, 2, None) => {
                        recovered_d0 = failed_write && csr == 0;
                        Some(csr)
                    }
                    (CSR, 2, Some(v)) => {
                        csr = v;
                        Some(0)
                    }
                    a => panic!("unexpected access {a:?}"),
                }
            },
            || {},
        );
        (result, op)
    };
    let (result, count) = run(0);
    assert!(result.is_ok());
    for op in 1..=count {
        assert!(run(op).0.is_err(), "operation {op}");
    }
}

#[test]
fn changed_registers_block_recovery_and_ignored_restore_is_detected() {
    for changed in [PM, 4, 0] {
        let waited = Cell::new(false);
        let mut command = COMMAND;
        let mut writes = Vec::new();
        let result = transition::sleep(
            ID,
            PM,
            None,
            |at, width, value| {
                if let Some(v) = value {
                    writes.push((at, v));
                }
                match (at, width, value) {
                    (0, 4, None) => Some(ID),
                    (PM, 4, None) if waited.get() && changed == PM => Some(0x0002_0001),
                    (PM, 4, None) => Some(0x0003_0001),
                    (4, 2, None) if waited.get() && changed == 4 => Some(STOPPED ^ 2),
                    (4, 2, None) => Some(command),
                    (4, 2, Some(STOPPED)) => {
                        command = STOPPED;
                        Some(0)
                    }
                    (4, 2, Some(COMMAND)) | (CSR, 2, Some(3)) => Some(0),
                    (CSR, 2, None) => Some(0),
                    a => panic!("unexpected access {a:?}"),
                }
            },
            || waited.set(true),
        );
        assert_eq!(command, STOPPED);
        if changed == 0 {
            assert_eq!(result, Err("command restore failed"));
            assert_eq!(writes, [(4, STOPPED), (CSR, 3), (4, COMMAND)]);
        } else {
            assert!(result.is_err());
            assert_eq!(writes, [(4, STOPPED), (CSR, 3)]);
        }
    }
}
