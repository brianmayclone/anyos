//! rustc +stable --edition 2021 --test tests/drivers/uhci_interrupt.rs
//! The interrupt queues of the UHCI driver, with this test as the controller.
#![allow(dead_code)]
mod memory {
    pub mod physmap {
        /// The test puts everything where virtual and physical are the same.
        pub fn ptr<T>(phys: u64) -> *mut T {
            phys as *mut T
        }
    }
}
const TD_ACTIVE: u32 = 1 << 23;
const TD_LOW_SPEED: u32 = 1 << 26;
const TD_ERR_MASK: u32 = 0x007e_0000;
const TD_NAK: u32 = 1 << 19;
const LP_TERMINATE: u32 = 1;
const LP_QH: u32 = 2;
const PID_IN: u8 = 0x69;
#[path = "../../drivers/usb/uhci/control.rs"]
mod control;

#[repr(C)]
struct UhciTd {
    link_ptr: u32,
    ctrl_status: u32,
    token: u32,
    buffer_ptr: u32,
    _sw: [u32; 4],
}
#[repr(C)]
struct UhciQh {
    head_link: u32,
    element_link: u32,
    _sw: [u32; 2],
}
fn make_token(pid: u8, address: u8, endpoint: u8, toggle: u8, len: u16) -> u32 {
    ((len as u32).wrapping_sub(1) & 0x7ff) << 21
        | (toggle as u32 & 1) << 19
        | (endpoint as u32 & 15) << 15
        | (address as u32 & 127) << 8
        | pid as u32
}
#[path = "../../drivers/usb/uhci/interrupt.rs"]
mod interrupt;
use interrupt::Slots;
use std::collections::{HashMap, VecDeque};

extern "C" {
    fn mmap(at: *mut u8, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut u8;
}
fn page() -> u64 {
    // private, anonymous and below 2 GiB
    let p = unsafe { mmap(std::ptr::null_mut(), 4096, 3, 0x02 | 0x20 | 0x40, -1, 0) } as u64;
    assert!(p != 0 && p < 1 << 31);
    p
}

#[derive(Default)]
struct Device {
    toggle: u32,
    reports: VecDeque<Vec<u8>>,
    stalls: bool,
    asked: usize,
    low: bool,
}
type Bus = HashMap<(u32, u32), Device>;
/// One frame: each queue head gets one transaction.
unsafe fn frame(slots: &Slots, bus: &mut Bus) {
    let mut link = slots.link();
    let mut heads = 0;
    while link & LP_TERMINATE == 0 {
        assert!(link & LP_QH != 0 && link & 0xc == 0);
        heads += 1;
        assert!(heads <= 16, "endless schedule");
        let qh = (link & !15) as u64 as *mut UhciQh;
        link = (*qh).head_link;
        if (*qh).element_link & LP_TERMINATE != 0 {
            continue;
        }
        assert!((*qh).element_link & 15 == 0);
        let td = (*qh).element_link as u64 as *mut UhciTd;
        if (*td).ctrl_status & TD_ACTIVE == 0 {
            continue;
        }
        let token = (*td).token;
        let status = &mut (*td).ctrl_status;
        assert_eq!(token & 255, PID_IN as u32);
        let found = bus.get_mut(&(token >> 8 & 127, token >> 15 & 15));
        let Some(d) = found.filter(|d| d.low == (*status & TD_LOW_SPEED != 0)) else {
            *status = *status & !(TD_ACTIVE | 3 << 27) | 1 << 18 | 1 << 22;
            continue;
        };
        d.asked += 1;
        if d.stalls {
            *status = *status & !TD_ACTIVE | 1 << 22;
        } else if let Some(bytes) = d.reports.front() {
            assert_eq!(token >> 19 & 1, d.toggle, "toggle");
            assert!(bytes.len() <= (((token >> 21) + 1) & 0x7ff) as usize);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), (*td).buffer_ptr as u64 as *mut u8, bytes.len());
            // The bit of an earlier refusal may stay.
            *status = *status & !(TD_ACTIVE | 0x7ff) | (bytes.len() as u32).wrapping_sub(1) & 0x7ff;
            d.reports.pop_front();
            d.toggle ^= 1;
            (*qh).element_link = (*td).link_ptr;
        } else {
            *status |= TD_NAK;
        }
    }
}
fn read(s: &mut Slots, now: u32, at: u8, toggle: &mut u8) -> Result<Vec<u8>, &'static str> {
    let mut out = [0; 64];
    s.poll(now, at, false, 0x81, 8, toggle, &mut out).map(|n| out[..n].to_vec())
}

#[test]
fn delivers_every_report_once_and_in_order() {
    let mut s = unsafe { Slots::new(page()) };
    let mut bus = Bus::new();
    for a in 1..=16 {
        bus.insert((a, 1), Device::default());
    }
    let mut toggles = [0u8; 17];
    let mut got = vec![Vec::new(); 17];
    // The clock wraps during the test.
    let start = u32::MAX - 500;
    for t in 0..2000u32 {
        for a in 1..=16u32 {
            if t < 1900 && t % (a * 7) == 0 {
                let bytes = (0..1 + t % 8).map(|i| (t + i) as u8).collect();
                bus.get_mut(&(a, 1)).unwrap().reports.push_back(bytes);
            }
        }
        unsafe { frame(&s, &mut bus) };
        if t % 5 == 0 {
            for a in 1..=16u8 {
                let bytes = read(&mut s, start.wrapping_add(t), a, &mut toggles[a as usize]).unwrap();
                if !bytes.is_empty() {
                    got[a as usize].push(bytes);
                }
            }
        }
    }
    for a in 1..=16u32 {
        let sent: Vec<Vec<u8>> = (0..1900u32)
            .filter(|t| t % (a * 7) == 0)
            .map(|t| (0..1 + t % 8).map(|i| (t + i) as u8).collect())
            .collect();
        assert_eq!(got[a as usize], sent, "device {a}");
    }
}
#[test]
fn an_error_ends_the_transfer_and_the_next_call_starts_again() {
    let mut s = unsafe { Slots::new(page()) };
    let mut bus = Bus::from([((3, 1), Device { stalls: true, ..Default::default() })]);
    let mut toggle = 0;
    assert_eq!(read(&mut s, 0, 3, &mut toggle), Ok(vec![]));
    unsafe { frame(&s, &mut bus) };
    assert!(read(&mut s, 1, 3, &mut toggle).is_err());
    let d = bus.get_mut(&(3, 1)).unwrap();
    (d.stalls, d.asked) = (false, 0);
    d.reports.push_back(vec![7; 8]);
    unsafe { frame(&s, &mut bus) };
    assert_eq!(bus[&(3, 1)].asked, 0);
    assert_eq!(read(&mut s, 2, 3, &mut toggle), Ok(vec![]));
    unsafe { frame(&s, &mut bus) };
    assert_eq!(read(&mut s, 3, 3, &mut toggle), Ok(vec![7; 8]));
    assert_eq!(toggle, 1);
}
#[test]
fn a_gone_device_gives_its_slot_back() {
    let mut s = unsafe { Slots::new(page()) };
    let mut bus = Bus::new();
    let mut toggles = [0u8; 40];
    for a in 1..=16u8 {
        assert_eq!(read(&mut s, 0, a, &mut toggles[a as usize]), Ok(vec![]));
        bus.insert((a as u32, 1), Device::default());
    }
    assert!(read(&mut s, 10, 17, &mut toggles[17]).is_err());
    // Only device 1 is still asked for.
    assert_eq!(read(&mut s, 900, 1, &mut toggles[1]), Ok(vec![]));
    assert_eq!(read(&mut s, 1100, 17, &mut toggles[17]), Ok(vec![]));
    for d in bus.values_mut() {
        d.asked = 0;
    }
    bus.insert((17, 1), Device::default());
    unsafe { frame(&s, &mut bus) };
    assert!(bus.iter().all(|(k, d)| d.asked == (k.0 == 1) as usize), "a slot is reused too early");
    assert_eq!(read(&mut s, 1102, 17, &mut toggles[17]), Ok(vec![]));
    bus.get_mut(&(17, 1)).unwrap().reports.push_back(vec![1, 2]);
    unsafe { frame(&s, &mut bus) };
    assert_eq!(read(&mut s, 1103, 17, &mut toggles[17]), Ok(vec![1, 2]));
}
#[test]
fn a_new_device_with_the_same_address_starts_over() {
    let mut s = unsafe { Slots::new(page()) };
    let mut bus = Bus::from([((5, 1), Device::default())]);
    bus.get_mut(&(5, 1)).unwrap().reports.push_back(vec![9]);
    let (mut toggle, mut out) = (0, [0; 64]);
    read(&mut s, 0, 5, &mut toggle).unwrap();
    unsafe { frame(&s, &mut bus) };
    assert_eq!(read(&mut s, 1, 5, &mut toggle), Ok(vec![9]));
    bus.insert((5, 1), Device { low: true, reports: [vec![4; 4]].into(), ..Default::default() });
    let mut toggle = 0;
    for now in 2..8 {
        let n = s.poll(now, 5, true, 1, 4, &mut toggle, &mut out).unwrap();
        if n > 0 {
            assert_eq!(out[..n], [4; 4]);
            return;
        }
        unsafe { frame(&s, &mut bus) };
    }
    panic!("no data");
}
#[test]
fn refuses_sizes_that_do_not_fit() {
    let mut s = unsafe { Slots::new(page()) };
    for length in [0, 65, 1024] {
        assert!(s.poll(0, 1, false, 1, length, &mut 0, &mut [0; 64]).is_err());
    }
}

/// Status word after `n` bytes
fn got(n: u32) -> u32 {
    n.wrapping_sub(1) & 0x7ff
}

#[test]
fn a_control_transfer_ends_early_at_a_short_answer_or_an_error() {
    use control::{stage, Stage};
    let at = |setup, data: &[(u32, u16)]| stage(setup, data.iter().copied());
    let done = got(8);
    assert_eq!(at(TD_ACTIVE, &[(TD_ACTIVE, 8)]), Stage::Busy);
    assert_eq!(at(done, &[]), Stage::Whole(0));
    assert_eq!(at(done, &[(got(8), 8), (TD_ACTIVE, 8)]), Stage::Busy);
    assert_eq!(at(done, &[(got(8), 8), (got(8), 8), (got(2), 2)]), Stage::Whole(18));
    // The controller never touches what comes after these.
    assert_eq!(at(done, &[(got(18), 64)]), Stage::Short(18));
    assert_eq!(at(done, &[(got(8), 8), (got(2), 8), (TD_ACTIVE, 8)]), Stage::Short(10));
    assert_eq!(at(done, &[(got(0), 64)]), Stage::Short(0));
    assert_eq!(at(1 << 22, &[(TD_ACTIVE, 8)]), Stage::Failed);
    assert_eq!(at(done, &[(1 << 18, 8), (TD_ACTIVE, 8)]), Stage::Failed);
    // It was refused before it came.
    assert_eq!(at(done | TD_NAK, &[(got(8) | TD_NAK, 8)]), Stage::Whole(8));
}
