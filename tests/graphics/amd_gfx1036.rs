//! Register-level model for GC 10.3.6. No PCI or physical device access.
use super::{amd::compute::gfx1036::queue::*, native::Adapter, Access, Pages, WORKSPACE_SIZE};
use std::sync::{
    atomic::{AtomicU64, AtomicUsize, Ordering},
    Arc, Mutex,
};

const CARD: Adapter = Adapter {
    pci_id: 0x13c01002,
    location: 0xc100000c,
};
const GPU: u64 = 1 << 32;
const DMA: u64 = 0x5_0000_0000;
const PAGE: usize = 4096;
const SELECT: usize = 0xdc2;
const REQ: usize = 0x162f;
const ACK: usize = 0x1641;
const ACTIVE: usize = 0x1fab;
const BELL: usize = 0x1fb8;
const DRAIN: usize = 0x1fc1;

struct State {
    regs: Mutex<Vec<u32>>,
    writes: Mutex<Vec<(usize, u32)>>,
    quarantined: AtomicUsize,
    time: AtomicU64,
}

struct Model {
    state: Arc<State>,
    resources: Resources,
    _ram: Pages,
    _doorbell: Pages,
    ignore: usize,
}
impl Model {
    fn new() -> Self {
        let ram = Pages::new(BYTES);
        let doorbell = Pages::new(PAGE);
        Self {
            state: Arc::new(State {
                regs: Mutex::new(vec![0; 0x2000]),
                writes: Mutex::default(),
                quarantined: AtomicUsize::new(0),
                time: AtomicU64::default(),
            }),
            resources: Resources {
                adapter: CARD,
                cpu: ram.0,
                dma: DMA,
                bytes: BYTES,
                mqd_vm0: 0x2_0100_0000,
                bell_cpu: doorbell.0,
                bell_dword: 0x408,
            },
            _ram: ram,
            _doorbell: doorbell,
            ignore: usize::MAX,
        }
    }
}

// SAFETY: all registers, the doorbell and DMA are private process memory.
// No asynchronous device can access anything after the last pin is dropped.
unsafe impl Owner for Model {
    fn resources(&self) -> Resources {
        self.resources
    }
    fn read(&self, reg: usize) -> u32 {
        self.state.regs.lock().unwrap()[reg]
    }
    fn write(&self, reg: usize, value: u32) {
        self.state.writes.lock().unwrap().push((reg, value));
        if reg == self.ignore {
            return;
        }
        let mut r = self.state.regs.lock().unwrap();
        r[reg] = value;
        if reg == REQ {
            r[ACK] = value & 65535
        }
        if reg == DRAIN && value == 1 {
            r[ACTIVE] = 0
        }
    }
    fn micros(&self) -> u64 {
        self.state.time.fetch_add(50, Ordering::Relaxed)
    }
    fn faulted(&self) -> bool {
        false
    }
    fn quarantine(&self) {
        self.state.quarantined.fetch_add(1, Ordering::AcqRel);
    }
}

#[test]
fn fresh_hqd_maps_only_the_shader_pages_and_drains_after_last_pin() {
    let owner = Model::new();
    let state = owner.state.clone();
    let lease = acquire(CARD, owner).unwrap();
    let b = lease.binding();
    let regs = state.regs.lock().unwrap().clone();
    assert_eq!(regs[SELECT], 0);
    assert_eq!(regs[0x1fac], 8);
    assert_eq!(regs[0x1fad], 0x5301);
    assert_eq!(regs[0x1fba], 0x18084509); // PQ control
    assert_eq!(regs[0x1fde], 1); // AQL control
    assert_eq!(regs[0x1fd1], 1 << 31);
    assert_eq!(regs[BELL], (1 << 30) | 0x1022);
    assert_eq!(regs[ACTIVE], 1);
    assert_eq!(regs[REQ], 0xf80100);
    assert_eq!(regs[0x1604], 0x2aaa07);
    let writes = state.writes.lock().unwrap().clone();
    assert_eq!(writes[0], (SELECT, 5));
    assert!(writes.ends_with(&[
        (BELL, 0x40001022),
        (0x1fd1, 1 << 31),
        (ACTIVE, 1),
        (SELECT, 0)
    ]));
    for n in 0..64 {
        assert_eq!(unsafe { *((b.ring + n * 64) as *const u32) }, 1);
    }
    assert_eq!(unsafe { *(b.producer as *const u64) }, 0);
    assert_eq!(unsafe { *(b.consumer as *const u64) }, 0);
    let mqd = unsafe { std::slice::from_raw_parts((b.ring + MQD_OFFSET) as *const u32, 512) };
    assert_eq!(mqd[0], 0xc0310800);
    assert_eq!(mqd[130], 0);
    assert_eq!(mqd[143], 0x1022);
    assert_eq!(&mqd[139..143], &[4160, 1, 4096, 1]);
    let root = (regs[0x1678] as u64) << 32 | regs[0x1677] as u64;
    let pte = |va: u64| {
        let mut addr = root;
        for shift in [39, 30, 21, 12] {
            let at =
                ((addr & 0xffff_ffff_f000) - DMA) as usize + 8 * ((va >> shift) & 511) as usize;
            assert!(at >= MQD_OFFSET + PAGE && at + 8 <= BYTES);
            addr = unsafe { *((b.ring + at) as *const u64) };
            if addr == 0 {
                break;
            }
        }
        addr
    };
    let code = include_bytes!("../../drivers/gpu/amd/glass.gfx1036");
    assert!(lease.upload(b"fake", Access::Program).is_none());
    let program = lease.upload(code, Access::Program).unwrap();
    let scene = lease.upload(&[1, 2, 3], Access::ReadOnly).unwrap();
    assert!(lease.upload(&[4], Access::ReadOnly).is_none());
    assert_eq!(pte(GPU), DMA | 0x3000000000067);
    assert_eq!(pte(b.workspace_va + WORKSPACE_SIZE as u64), 0);
    assert_eq!(pte(program.va()) & 0x7f, 0x37);
    assert_eq!(pte(scene.va()) & 0x300000000007f, 0x3000000000027);
    assert_eq!(pte(scene.va() - PAGE as u64), 0);
    assert_eq!(pte(GPU + MQD_OFFSET as u64), 0);
    assert_eq!(pte(GPU + MQD_OFFSET as u64 + PAGE as u64), 0);
    drop(scene);
    let replacement = lease.upload(&[4, 5], Access::ReadOnly).unwrap();
    drop(lease);
    drop(program);
    assert_eq!(state.regs.lock().unwrap()[ACTIVE], 1);
    drop(replacement);
    assert_eq!(state.regs.lock().unwrap()[ACTIVE], 0);
    assert_eq!(state.regs.lock().unwrap()[BELL], 0);
    assert_eq!(state.regs.lock().unwrap()[0x1604], 0);
    assert_eq!(state.quarantined.load(Ordering::Acquire), 0);
}

#[test]
fn refuses_aliases_and_wrong_pci_before_mmio() {
    for n in 0..6 {
        let mut model = Model::new();
        let state = model.state.clone();
        let r = &mut model.resources;
        match n {
            0 => r.dma += 1,
            1 => r.bell_cpu = r.cpu + MQD_OFFSET,
            2 => r.bell_dword |= 1,
            3 => r.adapter.location += 1,
            4 => r.mqd_vm0 += 64,
            _ => r.bytes -= 1,
        }
        assert!(acquire(CARD, model).is_err());
        assert!(state.writes.lock().unwrap().is_empty());
    }
}

#[test]
fn preserves_occupied_slots_and_rejects_stale_invalidation() {
    for (reg, value) in [
        (ACTIVE, 1),
        (SELECT, 7),
        (BELL, 1 << 30),
        (0x1604, 1),
        (ACK, 256),
        (0x1677, 7),
    ] {
        let model = Model::new();
        let state = model.state.clone();
        state.regs.lock().unwrap()[reg] = value;
        assert_eq!(acquire(CARD, model).err(), Some(Error::Busy));
        assert_eq!(state.regs.lock().unwrap()[reg], value);
        assert!(state
            .writes
            .lock()
            .unwrap()
            .iter()
            .all(|(r, _)| *r == SELECT));
    }
}

#[test]
fn failed_ack_or_hqd_activation_never_exposes_a_queue() {
    for reg in [REQ, ACTIVE, 0x1fac, BELL] {
        let mut model = Model::new();
        let state = model.state.clone();
        model.ignore = reg;
        let error = if reg == REQ || reg == ACTIVE {
            Error::Timeout
        } else {
            Error::Readback
        };
        assert_eq!(acquire(CARD, model).err(), Some(error));
        assert_eq!(state.regs.lock().unwrap()[SELECT], 0);
        assert_eq!(state.regs.lock().unwrap()[ACTIVE], 0);
        assert_eq!(state.quarantined.load(Ordering::Acquire), 1);
    }
}

#[test]
fn fault_quarantines_even_if_the_program_is_still_pinned() {
    let model = Model::new();
    let state = model.state.clone();
    let lease = acquire(CARD, model).unwrap();
    let pin = lease.upload(&[1, 2, 3], Access::ReadOnly).unwrap();
    lease.quarantine();
    lease.quarantine();
    drop(pin);
    assert!(lease.faulted());
    assert!(lease.upload(&[1], Access::ReadOnly).is_none());
    drop(lease);
    assert_eq!(state.quarantined.load(Ordering::Acquire), 1);
    assert!(!state.writes.lock().unwrap().contains(&(DRAIN, 1)));
}

#[test]
fn dma_runs_preserve_read_only_pages_and_both_guard_holes() {
    let base = 0x1000_0000;
    let r = runs(base, DMA).unwrap();
    assert_eq!(r.map(|p| p.writable), [true, false, false, true, false]);
    for part in r {
        assert_eq!(part.phys - base, part.io - DMA);
        assert_eq!(part.bytes % PAGE, 0);
    }
    for i in 0..4 {
        let hole = r[i + 1].io - r[i].io - r[i].bytes as u64;
        assert_eq!(hole, if i < 2 { PAGE as u64 } else { 0 });
    }
    assert_eq!(r[3].io, DMA + MQD_OFFSET as u64);
    assert_eq!(r[4].io + r[4].bytes as u64, DMA + BYTES as u64);
    for invalid in [0, 1, (1 << 47) - PAGE as u64, u64::MAX] {
        assert_eq!(runs(invalid, DMA), Err(Error::Mapping));
        assert_eq!(runs(base, invalid), Err(Error::Mapping));
    }
}

#[test]
fn does_not_drain_or_modify_a_reassigned_slot() {
    let owner = Model::new();
    let state = owner.state.clone();
    let lease = acquire(CARD, owner).unwrap();
    state.regs.lock().unwrap()[0x1fac] = 9;
    drop(lease);
    assert_eq!(state.regs.lock().unwrap()[ACTIVE], 1);
    assert!(!state.writes.lock().unwrap().contains(&(DRAIN, 1)));
    assert_eq!(state.quarantined.load(Ordering::Acquire), 1);
}
