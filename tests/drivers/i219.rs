//! rustc --edition 2021 --test tests/drivers/i219.rs
//! Exercise the production PCH controller with in-memory BAR and DMA pages.
extern crate alloc;
use std::cell::{Cell, UnsafeCell};
#[path = "../../drivers/network/i219/controller.rs"]
mod controller;
#[path = "../../drivers/network/i219/desktop.rs"]
mod desktop;
#[path = "../../drivers/network/i219/older.rs"]
mod older;
#[path = "../../drivers/network/i219/pch.rs"]
mod pch;
#[path = "../../drivers/network/watch.rs"]
mod watch;
use controller::*;
use pch::*;

struct Ring<D, const COUNT: usize> {
    base: u64,
    descriptors: Vec<UnsafeCell<D>>,
    packets: Vec<Vec<u8>>,
}
impl<D: Default, const COUNT: usize> Ring<D, COUNT> {
    fn new(base: u64) -> Self {
        Self {
            base,
            descriptors: (0..COUNT).map(|_| UnsafeCell::new(D::default())).collect(),
            packets: vec![vec![0; 2048]; COUNT],
        }
    }
    fn dma_base(&self) -> u64 {
        self.base
    }
    fn buffer_address(&self, i: usize) -> u64 {
        self.base + 4096 * (1 + i as u64)
    }
    fn descriptor(&self, i: usize) -> *mut D {
        self.descriptors[i].get()
    }
    unsafe fn transmit(&mut self, i: usize, data: &[u8]) {
        self.packets[i][..data.len()].copy_from_slice(data)
    }
    unsafe fn receive(&self, i: usize, len: usize, out: &mut Vec<Vec<u8>>) {
        out.push(self.packets[i][..len].to_vec())
    }
}
struct Model {
    master: bool,
    master_fail: Option<bool>,
    master_transitions: Vec<bool>,
    words: Vec<u32>,
    phy: [u16; 32],
    upper: std::collections::HashMap<(u16, usize), u16>,
    page: u16,
    family: Family,
    wait: Cell<u64>,
    fault: Option<u32>,
    ignore: Option<u32>,
    reclaim: bool,
    /// The PHY does not answer until its power was switched.
    silent: bool,
    toggles: u32,
    commands: Vec<u32>,
    /// Setting of the link between MAC and PHY, and speeds forced meanwhile
    between: u16,
    forced: u32,
    resets: u32,
    keeps_address: bool,
    keeps_queues: bool,
    /// A reset never ends.
    stuck: bool,
    port_hangs: bool,
    port_resets: u32,
}
impl Model {
    fn new() -> Self {
        let mut m = Self {
            master: true,
            master_fail: None,
            master_transitions: Vec::new(),
            words: vec![0; 0x6000 / 4],
            phy: [0; 32],
            upper: Default::default(),
            page: 0,
            family: Family::Cannon,
            wait: Cell::new(0),
            fault: None,
            ignore: None,
            reclaim: false,
            silent: false,
            toggles: 0,
            commands: Vec::new(),
            between: 0x0702,
            forced: 0,
            resets: 0,
            keeps_address: true,
            keeps_queues: false,
            stuck: false,
            port_hangs: false,
            port_resets: 0,
        };
        m.write(0x5400, 0x44332202);
        m.write(0x5404, 0x80006655);
        m.phy[0] = 0x800;
        m.phy[2] = 0x154;
        m.phy[3] = 0xa6;
        m
    }
}
impl Bus for Model {
    fn family(&self) -> Family {
        self.family
    }
    fn read(&self, reg: u32) -> u32 {
        self.words[(reg / 4) as usize]
    }
    fn write(&mut self, reg: u32, value: u32) {
        if matches!(reg, RX | TX) {
            assert!(!self.master, "ring changed while PCI bus mastering enabled");
            assert_eq!(self.read(STATUS) & GIO_MASTER_ENABLE, 0);
            assert_ne!(self.read(CTRL) & GIO_MASTER_DISABLE, 0);
        }
        if self.ignore == Some(reg) {
            return;
        }
        if reg == CTRL && value & 1 << 26 != 0 {
            assert_eq!(value & 1 << 31, 0, "the PHY is shared");
            assert!(!self.master, "reset during transfers");
            assert_ne!(self.read(EXTCNF) & 32, 0);
            self.resets += 1;
            if self.stuck {
                self.words[(CTRL / 4) as usize] = value;
                return;
            }
            if !self.keeps_queues {
                for reg in (RCTL..0x5000).step_by(4).filter(|r| *r != EXTCNF) {
                    self.words[(reg / 4) as usize] = 0;
                }
            }
            for reg in [CTRL, EXT, EXTCNF] {
                self.words[(reg / 4) as usize] = 0;
            }
            if !self.keeps_address {
                self.words[0x5400 / 4] = 0;
                self.words[0x5404 / 4] = 0;
            }
            return;
        }
        if reg == CTRL && value & 1 << 16 != 0 {
            assert_eq!(value & 1 << 17, 0);
            self.toggles += 1;
            self.silent = false;
        }
        if reg == 0x34 {
            assert_ne!(self.read(EXTCNF) & 32, 0);
            assert_eq!(value >> 16 & 0x1f, 7);
            if value & 1 << 21 == 0 {
                self.between = value as u16;
            }
            self.words[0x34 / 4] = u32::from(self.between);
            return;
        }
        self.forced += u32::from(reg == EXT && value & 1 << 15 != 0);
        let slot = &mut self.words[(reg / 4) as usize];
        *slot = value;
        if reg != MDIC {
            return;
        }
        self.commands.push(value);
        if self.silent {
            return;
        }
        if let Some(f) = self.fault {
            *slot = f;
            return;
        }
        assert_ne!(self.words[(EXTCNF / 4) as usize] & 32, 0);
        if self.reclaim {
            self.words[(EXTCNF / 4) as usize] = 0x80;
        }
        let addr = (value >> 21) & 31;
        let r = ((value >> 16) & 31) as usize;
        assert_eq!(addr, if r == 31 || r > 15 && self.page >= 768 { 1 } else { 2 });
        if r == 31 {
            self.page = value as u16 >> 5;
        }
        let page = self.page;
        let slot = match (r, page) {
            (0..=15 | 31, _) | (_, 0) => &mut self.phy[r],
            _ => self.upper.entry((page, r)).or_default(),
        };
        if value & (1 << 26) != 0 {
            // A reset of the port ends by itself, or never.
            let ends = r == 0 && !self.port_hangs;
            *slot = value as u16 & if ends { !0x8000 } else { !0 };
            self.port_resets += u32::from(r == 0 && value & 0x8000 != 0);
        }
        let result = u32::from(*slot);
        self.words[(reg / 4) as usize] = value | 1 << 28 | result;
    }
    fn set_bus_master(&mut self, enable: bool) -> bool {
        if self.master_fail == Some(enable) {
            return false;
        }
        if enable {
            assert_eq!(self.read(CTRL) & GIO_MASTER_DISABLE, 0);
            assert_eq!(self.read(RX + 8), 1024);
            assert_eq!(self.read(TX + 8), 1024);
            assert_eq!(self.read(RCTL) & ENABLE, 0);
        }
        self.master = enable;
        self.master_transitions.push(enable);
        true
    }
    fn wait_us(&self, us: u64) {
        self.wait.set(self.wait.get() + us)
    }
}

fn setup(m: Model) -> Result<Controller<Model>> {
    Controller::new(m, Queue::new(0x120000), Queue::new(0x220000))
}
fn running() -> Controller<Model> {
    let mut nic = setup(Model::new()).unwrap();
    nic.start().unwrap();
    nic.bus.write(STATUS, 2);
    nic
}

#[test]
fn pci_preflight_is_specific_and_bounded() {
    let config = config(0x0d4f);
    assert_eq!(pci_base(|o| config[o as usize / 4]), Some(0xf0000000));
    for (i, v) in [
        (0, 0x0d4f1002),
        (0, 0x15338086),
        (0, 0x125b8086),
        (0, 0x15f38086),
        (1, u32::MAX),
        (0, 0x100e8086),
        (2, 0x02800000),
        (4, 0xf0000001),
        (4, 0xf0001000),
        (50, 0xc801),
        (51, 3),
        (50, 0x10005),
        (50, 0x80000011),
    ] {
        let mut bad = config;
        bad[i] = v;
        assert_eq!(pci_base(|o| bad[o as usize / 4]), None)
    }
}
#[test]
fn remote_management_is_no_obstacle() {
    for (reg, val) in [
        (0x5b54, 0x8004),
        (0x5b54, 1 << 24),
        (0x5820, 1),
        (0x5820, 2),
        (0x5820, 1 << 17),
        (0x5820, 1 << 21),
    ] {
        let mut m = Model::new();
        m.write(reg, val);
        let mut nic = setup(m).unwrap();
        nic.start().unwrap();
        assert_eq!(nic.bus.resets, 0);
        assert_eq!(nic.bus.read(reg), val);
        assert!(found(&nic.bus).iter().any(|(name, value)| *value == val && matches!(*name, "fwsm" | "manc")));
        nic.bus.write(STATUS, 2 | LINK);
        nic.poll(&mut Vec::new());
        assert_eq!(nic.bus.read(TIPG) & 0x3ff, 8);
    }
    let mut m = Model::new();
    m.family = Family::Cougar;
    m.write(0x5b54, 1 << 24);
    assert!(prepare(&mut m).is_err());
}
/// As after a start over the network
#[test]
fn stop_what_the_firmware_left_running() {
    for left in [
        &[(RCTL, 0x8002), (TCTL, 0xa)][..],
        &[(TX, 0x9000), (TX + 8, 256), (TX + TAIL, 1)],
        &[(TX + 0x108, 1024)],
        &[(RX + 0x108, 1024)],
        &[(EXT, DRV_LOAD), (RCTL, 2), (EXTCNF, 0x80)],
    ] {
        for keeps_address in [true, false] {
            let mut m = Model::new();
            m.keeps_address = keeps_address;
            for &(reg, value) in left {
                m.words[(reg / 4) as usize] = value;
            }
            let mut nic = setup(m).unwrap();
            assert_eq!(nic.bus.resets, 1);
            assert_eq!(nic.mac, [2, 0x22, 0x33, 0x44, 0x55, 0x66]);
            assert_eq!(nic.bus.read(EXTCNF) & 32, 0);
            nic.start().unwrap();
            assert_eq!(nic.bus.read(RX), 0x120000);
        }
    }
}
#[test]
fn refuse_an_adapter_that_does_not_stop() {
    // Requests never end: no reset, and the rings are not touched.
    let mut m = Model::new();
    m.words[(RCTL / 4) as usize] = 2;
    m.write(STATUS, GIO_MASTER_ENABLE);
    assert!(prepare(&mut m).is_err());
    assert_eq!(m.resets, 0);
    // The firmware keeps the PHY.
    let mut m = Model::new();
    m.words[(RCTL / 4) as usize] = 2;
    m.write(EXTCNF, 0xa0);
    assert!(prepare(&mut m).is_err());
    assert_eq!((m.resets, m.read(EXTCNF)), (0, 0xa0));
    // The reset has no effect.
    let mut m = Model::new();
    m.words[(RCTL / 4) as usize] = 2;
    m.ignore = Some(RCTL);
    m.keeps_queues = true;
    assert!(prepare(&mut m).is_err());
    // The reset never ends. The firmware gets the PHY back all the same.
    let mut m = Model::new();
    m.words[(RCTL / 4) as usize] = 2;
    m.write(EXTCNF, 0x80);
    m.stuck = true;
    assert_eq!(prepare(&mut m), Err("PCH reset did not finish"));
    assert_eq!((m.resets, m.read(EXTCNF)), (1, 0x80));
}
#[test]
fn skip_resets_in_progress_and_invalid_receive_addresses() {
    for (reg, val) in [
        (EXT, 0x800),
        (0x5400, 1),
        (0x5404, 0),
        (STATUS, u32::MAX),
    ] {
        let mut m = Model::new();
        m.write(reg, val);
        assert!(prepare(&mut m).is_err());
        assert!(m.commands.is_empty())
    }
}
#[test]
fn do_not_steal_phy_ownership() {
    let mut m = Model::new();
    m.write(EXTCNF, 0xa0);
    assert!(prepare(&mut m).is_err());
    assert_eq!(m.wait.get(), 100000);
    assert_eq!(m.read(EXTCNF), 0xa0);
    assert!(m.commands.is_empty())
}
#[test]
fn mdic_error_wrong_register_timeout_and_bad_id_release_swflag() {
    for fault in [Some(0x50020000), Some(0x10030000), Some(0), None] {
        let mut m = Model::new();
        m.write(EXTCNF, 0x80);
        m.phy[3] = 0xb0;
        m.fault = fault;
        assert!(prepare(&mut m).is_err());
        assert_eq!(m.read(EXTCNF), 0x80);
        assert!(m.wait.get() <= 96000);
        assert!(m.commands.iter().all(|v| v & (1 << 26) == 0));
    }
}
#[test]
fn negotiate_copper_and_observe_real_carrier() {
    let mut nic = setup(Model::new()).unwrap();
    assert_eq!(nic.mac, [2, 0x22, 0x33, 0x44, 0x55, 0x66]);
    assert_eq!(nic.bus.phy[0], 0x1200);
    assert_eq!(nic.bus.phy[4], 0x1e1);
    assert_eq!(nic.bus.phy[9], 0x200);
    assert_eq!(nic.bus.phy[18], 0x400);
    assert_eq!(nic.bus.phy[22], 0x8c00);
    assert_eq!(nic.bus.read(TCTL) & ENABLE, 0);
    nic.start().unwrap();
    assert!(!nic.link());
    assert!(!nic.send(&[1; 64]));
    nic.bus.write(STATUS, 2);
    assert!(nic.link());
    nic.enable(false);
    assert!(!nic.link());
    assert_eq!(nic.bus.read(RCTL) & ENABLE, 0);
    nic.enable(true);
    assert!(nic.link());
    nic.bus.write(STATUS, u32::MAX);
    assert!(!nic.link());
}
#[test]
fn announces_frames_only_if_somebody_listens() {
    for listens in [false, true] {
        let mut nic = setup(Model::new()).unwrap();
        nic.announces = listens;
        nic.start().unwrap();
        assert_eq!(nic.bus.read(0xd0), if listens { 0xd0 } else { 0 });
        nic.bus.write(0xd0, 0);
        nic.pause().unwrap();
        nic.resume().unwrap();
        assert_eq!(nic.bus.read(0xd0), if listens { 0xd0 } else { 0 });
    }
    assert!(received(0x80) && !received(4) && !received(0) && !received(u32::MAX));
}
#[test]
fn retain_working_phy_and_verify_dma_layout() {
    let mut m = Model::new();
    m.phy[0] = 0x1000;
    m.write(STATUS, 2);
    let mut nic = setup(m).unwrap();
    assert_eq!(nic.bus.commands.len(), 3);
    assert_eq!(nic.bus.read(RX), 0x120000);
    assert_eq!(nic.bus.read(TX), 0x220000);
    assert_eq!(nic.bus.read(RX + 8), 1024);
    assert_eq!(nic.bus.read(RX + TAIL), 0);
    nic.start().unwrap();
    assert_eq!(nic.bus.read(RX + TAIL), 63);
    assert_eq!(unsafe { nic.rx.descriptor(0).read().addr }, 0x121000);
}
#[test]
fn refuse_unlatched_registers() {
    let mut m = Model::new();
    m.ignore = Some(TX);
    assert!(setup(m).is_err());
    for r in [CTRL, EXT, RCTL, TCTL, RFCTL] {
        let mut m = Model::new();
        m.ignore = Some(r);
        assert!(setup(m).is_err());
    }
    for r in [TCTL, RCTL, RX + TAIL] {
        let mut nic = setup(Model::new()).unwrap();
        nic.bus.ignore = Some(r);
        assert!(nic.start().is_err())
    }
}
#[test]
fn tx_never_overwrites_pending_frames_and_counts_completions() {
    let mut nic = running();
    assert!(!nic.send(&[0; 13]));
    assert!(!nic.send(&[0; 1519]));
    for i in 0..N - 1 {
        assert!(nic.send(&[i as u8; 64]))
    }
    assert!(!nic.send(&[0; 64]));
    assert_eq!(nic.stats.1, 0);
    assert_eq!(unsafe { nic.tx.descriptor(0).read().lower }, 0x0b000040);
    assert_eq!(nic.tx.packets[1][..64], [1; 64]);
    unsafe {
        (*nic.tx.descriptor(0)).upper = 1;
        (*nic.tx.descriptor(1)).upper = 3;
    }
    assert!(nic.send(&[0; 64]));
    assert_eq!(nic.bus.read(TX + TAIL), 0);
    assert_eq!(nic.stats, (0, 1, 0, 64, 0, 1));
}
#[test]
fn rx_wraps_and_drops_bad_or_split_frames() {
    let mut nic = running();
    let mut out = Vec::new();
    for i in 0..N + 3 {
        let j = i % N;
        let (len, status) = match i {
            0 => (64, 0x103),
            1 => (2080, 3),
            2 => (4, 3),
            63 => (80, 1),
            _ => (64, 3),
        };
        nic.rx.packets[j][0] = i as u8;
        unsafe {
            (*nic.rx.descriptor(j)).lower = len;
            (*nic.rx.descriptor(j)).upper = status
        }
        nic.poll(&mut out);
        assert_eq!(nic.bus.read(RX + TAIL), j as u32);
        assert_eq!(unsafe { nic.rx.descriptor(j).read().upper }, 0);
    }
    assert_eq!(out.len(), 62);
    assert_eq!(out.last().unwrap()[0], 66);
    assert_eq!(nic.stats, (62, 0, 62 * 64, 0, 4, 0));
}

#[test]
fn dma_handoff_requires_idle_master_and_verified_command() {
    let mut m = Model::new();
    m.write(CTRL, 0x40);
    m.write(STATUS, GIO_MASTER_ENABLE);
    assert!(quiesce(&mut m).is_err());
    assert_eq!(m.wait.get(), 80_000);
    assert!(m.master_transitions.is_empty());
    assert_eq!(m.read(CTRL), 0x40);
    m.write(STATUS, 0);
    m.master_fail = Some(false);
    assert!(quiesce(&mut m).is_err());
    assert_eq!(m.read(CTRL), 0x40);
    assert!(m.master_transitions.is_empty());
    m.master_fail = Some(true);
    assert!(setup(m).is_err());
}

#[test]
fn pch_disables_nfs_filters_before_reenabling_bus_master() {
    let mut m = Model::new();
    m.write(RFCTL, 0x9000);
    let nic = setup(m).unwrap();
    assert_eq!(nic.bus.master_transitions, [false, true]);
    assert_eq!(nic.bus.read(RFCTL), 0x10c0);
}

fn config(id: u16) -> [u32; 64] {
    let mut config = [0u32; 64];
    config[0] = u32::from(id) << 16 | 0x8086;
    config[1] = 0x100000;
    config[2] = 0x02000003;
    config[4] = 0xf0000000;
    config[13] = 0xc8;
    config[50] = 1;
    config
}

#[test]
fn firmware_reclaim_stops_mdio_before_next_command() {
    let mut m = Model::new();
    m.reclaim = true;
    assert!(prepare(&mut m).is_err());
    assert_eq!(m.commands.len(), 1);
    assert_eq!(m.read(EXTCNF), 0x80);
    assert!(m.master_transitions.is_empty());
}

#[test]
fn failed_resume_or_doorbell_stops_both_engines() {
    for reg in [TCTL, RCTL, RX + TAIL] {
        let mut nic = setup(Model::new()).unwrap();
        nic.bus.ignore = Some(reg);
        assert!(nic.start().is_err());
        assert!(!nic.enabled);
        assert_eq!((nic.bus.read(TCTL) | nic.bus.read(RCTL)) & ENABLE, 0);
    }
}

#[test]
fn cnp_family_copper_tx_rx() {
    for (lm, v) in [
        (0x15bd, 0x15be),
        (0x15bb, 0x15bc),
        (0x15df, 0x15e0),
        (0x15e1, 0x15e2),
        (0x0d4e, 0x0d4f),
        (0x0d4c, 0x0d4d),
    ] {
        for id in [lm, v] {
            let config = config(id);
            assert_eq!(pci_base(|o| config[o as usize / 4]), Some(0xf0000000));
            let mut nic = running();
            let mut packet = [0u8; 64];
            packet[0..6].copy_from_slice(&nic.mac);
            packet[6..12].copy_from_slice(&[2, 0, 0, 0, 0, 1]);
            packet[12..14].copy_from_slice(&[0x88, 0xb5]);
            packet[14..16].copy_from_slice(&id.to_le_bytes());
            assert!(nic.send(&packet));
            assert_eq!(nic.bus.read(TX + TAIL), 1);
            nic.rx.packets[0].copy_from_slice(&nic.tx.packets[0]);
            unsafe {
                (*nic.tx.descriptor(0)).upper = 1;
                (*nic.rx.descriptor(0)).lower = packet.len() as u32;
                (*nic.rx.descriptor(0)).upper = 3;
            }
            let mut out = Vec::new();
            nic.poll(&mut out);
            assert_eq!(out, [packet]);
            assert_eq!(nic.stats, (1, 1, 64, 64, 0, 0));
        }
    }
}

#[test]
fn resume_refuses_reset_or_foreign_queue_state_before_enabling_dma() {
    for (reg, value) in [
        (RX, 0),
        (RX + 4, 1),
        (TX, 0),
        (TX + 4, 1),
        (RX + 8, 0),
        (TX + 8, 0),
        (RX + 0x108, 1024),
        (TX + 0x108, 1024),
        (CTRL, GIO_MASTER_DISABLE),
        (STATUS, u32::MAX),
        (EXT, 0),
    ] {
        let mut nic = running();
        nic.enable(false);
        // Model a register change outside the driver's ownership.
        nic.bus.words[reg as usize / 4] = value;
        nic.enable(true);
        assert!(!nic.enabled, "unexpected resume after change at {reg:x}");
        assert!(!nic.send(&[1; 64]));
        assert_eq!((nic.bus.read(TCTL) | nic.bus.read(RCTL)) & ENABLE, 0);
    }
}

/// A sleep takes the power away. The address may be gone, and the PHY may be
/// back on the management bus.
#[test]
fn works_again_after_losing_all_registers() {
    for (smbus, address) in [(false, true), (false, false), (true, false)] {
        let mut nic = running();
        assert!(nic.send(&[1; 64]));
        nic.pause().unwrap();
        assert!(!nic.bus.master && !nic.enabled);
        let old = std::mem::replace(&mut nic.bus, Model::new());
        nic.bus.master = false;
        nic.bus.phy = old.phy;
        if !address {
            nic.bus.write(0x5400, 0);
            nic.bus.write(0x5404, 0);
        }
        if smbus {
            nic.bus.write(EXT, 0x800);
            nic.bus.write(0x5b54, 1 << 6);
        }
        nic.resume().unwrap();
        nic.bus.write(STATUS, 2);
        assert_eq!(nic.bus.read(EXT) & 0x800, 0);
        assert_eq!(nic.bus.read(0x5400), 0x44332202);
        assert_eq!(nic.bus.read(0x5404), 0x80006655);
        assert_eq!(nic.bus.read(RX + TAIL), 63);
        assert!(nic.link() && nic.send(&[1; 64]));
        assert_eq!(nic.bus.read(TX + TAIL), 1);
    }
}
#[test]
fn works_again_after_a_sleep_that_did_not_happen() {
    let mut nic = running();
    assert!(nic.send(&[1; 64]));
    nic.pause().unwrap();
    nic.resume().unwrap();
    assert!(nic.link() && nic.send(&[1; 64]));
    assert_eq!(nic.bus.read(TX + TAIL), 1);
}
#[test]
fn a_frame_that_stays_unsent_or_an_engine_that_stops_is_noticed() {
    use watch::Sign;
    let mut nic = running();
    assert!(nic.sign() == Sign::Idle);
    assert!(nic.send(&[1; 64]) && nic.send(&[2; 64]));
    assert!(nic.sign() == Sign::Sending(0));
    unsafe { (*nic.tx.descriptor(0)).upper = 1 };
    assert!(nic.sign() == Sign::Sending(1), "the next one is waiting now");
    nic.bus.write(STATUS, 0);
    assert!(nic.sign() == Sign::Idle, "nothing can be sent without a cable");
    nic.bus.write(STATUS, 2);
    let on = nic.bus.read(TCTL);
    nic.bus.write(TCTL, on & !ENABLE);
    assert!(nic.sign() == Sign::Off);
    nic.pause().unwrap();
    assert!(nic.sign() == Sign::Idle, "switched off on purpose");
    nic.resume().unwrap();
    nic.bus.write(STATUS, 2);
    assert!(nic.sign() == Sign::Idle && nic.send(&[3; 64]));
}
#[test]
fn stays_off_while_firmware_holds_the_phy_after_waking() {
    for firmware in [0, 1 << 6 | 1 << 24] {
        let mut nic = running();
        nic.pause().unwrap();
        nic.bus = Model::new();
        nic.bus.master = false;
        nic.bus.write(EXT, 0x800);
        nic.bus.write(0x5b54, firmware);
        assert!(nic.resume().is_err());
        assert!(!nic.bus.master && !nic.enabled);
        // A later attempt succeeds once the firmware lets go.
        nic.bus.write(0x5b54, 1 << 6);
        nic.resume().unwrap();
        assert!(nic.enabled);
    }
}

#[test]
fn an_adapter_that_did_not_wake_is_started_again_later() {
    let mut nic = running();
    nic.pause().unwrap();
    nic.bus = Model::new();
    nic.bus.master = false;
    nic.bus.write(EXT, 0x800);
    assert!(nic.resume().is_err());
    // What sleep does after its last attempt, then the registration
    assert!(nic.start_anew().is_err());
    nic.enable(true);
    nic.bus.write(STATUS, 2);
    assert!(!nic.link(), "its cable must not make it the preferred one");
    let (mut starts, mut now) = (0, 0);
    while !nic.link() {
        now += 100;
        assert!(now < 60_000, "given up");
        let sign = nic.sign();
        if nic.watch.look(sign, now) {
            starts += 1;
            if starts == 2 {
                nic.bus.write(0x5b54, 1 << 6);
            }
            assert_eq!(nic.start_anew().is_ok(), starts == 2);
            nic.bus.write(STATUS, 2);
        }
    }
    assert_eq!(starts, 2);
    assert!(nic.enabled && nic.bus.master && nic.send(&[1; 64]));
}

#[test]
fn every_generation_is_known_once() {
    use Family::*;
    for (family, count) in [(Ich8, 8), (Ich9, 9), (Ich10, 6), (Ibex, 4), (Cougar, 2), (Lynx, 8), (Sunrise, 11), (Cannon, 28), (Meteor, 16)] {
        let ids = (0..=u16::MAX).filter(|&id| crate::family(id) == Some(family));
        assert_eq!(ids.count(), count, "{family:?}");
    }
    assert_eq!(name(0x153a), Some("Intel Ethernet Connection I217"));
    assert_eq!(name(0x15a1), Some("Intel Ethernet Connection I218"));
    assert_eq!(name(0x57ba), Some("Intel Ethernet Connection I219"));
    assert_eq!(name(0x15f3), None); // I225
}
#[test]
fn sunrise_sends_with_two_open_requests() {
    for (family, corrupted, requests) in [
        (Family::Lynx, 0, 3),
        (Family::Sunrise, 1 << 16, 2),
        (Family::Cannon, 0, 3),
        (Family::Meteor, 0, 3),
    ] {
        let mut m = Model::new();
        m.family = family;
        m.write(TX + 0x40, 3 << 28);
        let nic = setup(m).unwrap();
        assert_eq!(nic.bus.read(0xf28), corrupted);
        assert_eq!(nic.bus.read(TX + 0x40), 0x0d80_0000 | requests << 28);
    }
}
#[test]
fn timing_follows_the_link_speed() {
    // Status, gap between frames, latency, clock gate, FIFO distance
    for (status, gap, latency, clock, distance) in [
        (0x02, 0xff, 0, 0x3e8, 0xc023),
        (0x43, 0x0c, 1, 0x3e8, 0xc023),
        (0x83, 0x08, 1, 0xfa, 0x18 << 2),
    ] {
        let mut nic = setup(Model::new()).unwrap();
        nic.start().unwrap();
        nic.poll(&mut Vec::new());
        assert!(nic.bus.upper.is_empty());
        nic.bus.write(STATUS, status);
        nic.poll(&mut Vec::new());
        assert_eq!(nic.bus.read(TIPG) & 0x3ff, gap);
        assert_eq!((nic.bus.phy[16], nic.bus.phy[17]), (0xb20c, latency));
        assert_eq!(nic.bus.upper[&(772, 28)], clock);
        assert_eq!(nic.bus.upper[&(776, 20)], distance);
        assert_eq!(nic.bus.upper.get(&(770, 17)).copied(), (status & 0x80 != 0).then_some(0x200));
        assert_eq!(nic.bus.read(EXTCNF) & 32, 0);
        // Once for each change of the link
        let commands = nic.bus.commands.len();
        nic.poll(&mut Vec::new());
        assert_eq!(nic.bus.commands.len(), commands);
    }
}
#[test]
fn timing_waits_for_the_firmware() {
    let mut nic = running();
    nic.bus.write(EXTCNF, 0x20);
    let commands = nic.bus.commands.len();
    nic.poll(&mut Vec::new());
    assert_eq!(nic.bus.commands.len(), commands);
    nic.bus.write(EXTCNF, 0);
    nic.poll(&mut Vec::new());
    assert!(nic.bus.commands.len() > commands);
}
#[test]
fn timing_waits_for_remote_management_as_long_as_it_takes() {
    let mut nic = running();
    nic.bus.write(EXTCNF, 0x20);
    let commands = nic.bus.commands.len();
    for _ in 0..10_000 {
        nic.poll(&mut Vec::new());
    }
    assert_eq!(nic.bus.commands.len(), commands);
    nic.bus.write(EXTCNF, 0);
    nic.poll(&mut Vec::new());
    assert!(nic.bus.commands.len() > commands);
}
#[test]
fn a_dead_phy_is_asked_three_times_until_the_link_changes() {
    let mut nic = running();
    nic.bus.fault = Some(0);
    let commands = nic.bus.commands.len();
    for _ in 0..1000 {
        nic.poll(&mut Vec::new());
        // The firmware may use the PHY in between.
        nic.bus.write(EXTCNF, 0x20);
        nic.poll(&mut Vec::new());
        nic.bus.write(EXTCNF, 0);
    }
    assert_eq!(nic.bus.commands.len(), commands + 3);
    let status = nic.bus.read(STATUS);
    nic.bus.write(STATUS, 0);
    nic.poll(&mut Vec::new());
    nic.bus.write(STATUS, status);
    nic.bus.fault = None;
    nic.poll(&mut Vec::new());
    assert!(nic.bus.commands.len() > commands + 4);
}
#[test]
fn core_ultra_sleeps_less_deeply() {
    let mut m = Model::new();
    m.family = Family::Meteor;
    m.upper.insert((770, 21), 0x1fc1);
    m.write(0x5bc0, 0x00c0_0001);
    let nic = setup(m).unwrap();
    assert_eq!(nic.bus.read(0x5bc0), 0x0080_0001);
    assert_eq!(nic.bus.upper[&(770, 21)], 0x1f01);
}

fn cougar() -> Model {
    let mut m = Model::new();
    m.family = Family::Cougar;
    m.phy[3] = 0x0092;
    m
}
#[test]
fn chips_of_2011_and_2012_get_their_own_settings() {
    for id in [0x1502, 0x1503] {
        assert_eq!(family(id), Some(Family::Cougar));
        assert_eq!(name(id), Some("Intel 82579 Gigabit Ethernet"));
        let config = config(id);
        assert_eq!(pci_base(|o| config[o as usize / 4]), Some(0xf0000000));
    }
    let nic = setup(cougar()).unwrap();
    // Slow access comes before all other registers of the PHY.
    assert_eq!(nic.bus.upper[&(769, 16)], 0x400);
    let first_write = nic.bus.commands.iter().position(|c| c & 1 << 26 != 0).unwrap();
    assert_eq!(nic.bus.commands[first_write] as u16, 769 << 5);
    // Two thresholds that keep a noisy link up
    let values: Vec<_> = nic.bus.commands.iter().filter(|&&c| matches!(c >> 16, 0x450 | 0x451)).map(|&c| c as u16).collect();
    assert_eq!(values, [0x084f, 0x34, 0x2411, 5]);
    assert_eq!(nic.bus.phy[0], 0x1200);
    assert_eq!(nic.bus.read(TX + 0x40), 0x0d80_0000);
}
#[test]
fn the_phy_must_belong_to_the_generation() {
    let mut old = cougar();
    old.phy[3] = 0xa6;
    assert!(setup(old).is_err());
    let mut new = Model::new();
    new.phy[3] = 0x92;
    assert!(setup(new).is_err());
}
#[test]
fn chips_of_2011_and_2012_follow_the_link() {
    // Status, gap, latency, sleep of the link allowed, preambles, beacon
    for (status, gap, latency, sleep, preamble, beacon) in [
        (0x02, 0xff, 0, 0x4000, 0x1000, 3),
        (0x03, 0x08, 1, 0x4000, 0, 3),
        (0x42, 0x08, 1, 0, 0x1000, 0),
        (0x43, 0x08, 1, 0, 0, 0),
        (0x83, 0x08, 1, 0, 0, 0),
    ] {
        let mut m = cougar();
        m.upper.insert((770, 17), 0x4001);
        m.upper.insert((770, 16), 0x7204);
        let mut nic = setup(m).unwrap();
        nic.start().unwrap();
        nic.bus.write(STATUS, status);
        nic.poll(&mut Vec::new());
        assert_eq!(nic.bus.read(TIPG) & 0x3ff, gap);
        assert_eq!((nic.bus.phy[16], nic.bus.phy[17]), (0x3412, latency));
        assert_eq!(nic.bus.upper[&(770, 17)], sleep | 1);
        assert_eq!(nic.bus.upper[&(770, 16)], 0x204 | preamble);
        assert_eq!(nic.bus.read(0x24) & 7, beacon);
        // Registers of later generations stay untouched.
        assert!(!nic.bus.upper.contains_key(&(772, 28)));
        assert!(!nic.bus.upper.contains_key(&(776, 20)));
        assert_eq!(nic.bus.read(EXTCNF) & 32, 0);
    }
}
#[test]
fn a_silent_phy_of_2011_is_switched_off_and_on() {
    for (firmware, works) in [(1 << 6, true), (0, false)] {
        let mut m = cougar();
        m.write(0x5b54, firmware);
        m.silent = true;
        assert_eq!(setup(m).is_ok(), works);
    }
    // One that answers keeps its power.
    let mut m = cougar();
    m.write(0x5b54, 1 << 6);
    let nic = setup(m).unwrap();
    assert_eq!(nic.bus.toggles, 0);
}

fn ibex(revision: u16) -> Model {
    let mut m = Model::new();
    m.family = Family::Ibex;
    m.phy[3] = 0x0050 | revision;
    m.upper.insert((769, 17), 0x5a34);
    m
}
#[test]
fn chips_of_2010_get_their_own_settings() {
    for id in [0x10ea, 0x10eb] {
        assert_eq!(family(id), Some(Family::Ibex));
        assert_eq!(name(id), Some("Intel 82577 Gigabit Ethernet"));
        let config = config(id);
        assert_eq!(pci_base(|o| config[o as usize / 4]), Some(0xf0000000));
    }
    for revision in 0..5 {
        let nic = setup(ibex(revision)).unwrap();
        // Slow access comes before all other registers of the PHY.
        let first_write = nic.bus.commands.iter().position(|c| c & 1 << 26 != 0).unwrap();
        assert_eq!(nic.bus.commands[first_write] as u16, 769 << 5);
        assert_eq!(nic.bus.upper[&(769, 16)], 0x400);
        assert_eq!(nic.bus.upper[&(769, 17)], 0x34);
        assert_eq!(nic.bus.upper.get(&(769, 25)).is_some(), matches!(revision, 1 | 2));
        assert_eq!((nic.bus.phy[16], nic.bus.phy[17]), (0x0887, 0x34));
        assert_eq!(nic.bus.phy[0], 0x1200);
        assert_eq!((nic.bus.between, nic.bus.forced), (0x0700, 1));
        assert_eq!(nic.bus.read(CTRL) & (0x300 | 1 << 11), 0, "speed stays forced");
        assert_eq!(nic.bus.read(EXT) & 1 << 15, 0);
        assert_eq!(nic.bus.read(0x5f50), 0x6565_6565);
        assert_eq!(nic.bus.read(EXTCNF) & 32, 0);
        assert!(!nic.bus.upper.contains_key(&(768, 25)), "the chip does it by itself");
    }
}
#[test]
fn settings_of_the_board_of_2010() {
    // Settings of the board, of the port before and after
    for (board, before, after) in
        [(0, 0x0044, 0x0400), (0, 0x0001, 0x0001), (1 << 6, 0, 0x0440), (1 << 1, 0, 0x0404), (1 << 6 | 2, 0x44, 0x44)]
    {
        for (left_to_us, held) in [(true, 0), (false, 1 << 3)] {
            let mut m = ibex(3);
            m.write(0x28, 1 << 27);
            m.write(0xf10, board);
            m.write(EXTCNF, held);
            m.upper.insert((768, 25), before);
            let nic = setup(m).unwrap();
            assert_eq!(nic.bus.upper[&(768, 25)], if left_to_us { after } else { before });
        }
    }
}
#[test]
fn chips_of_2010_follow_the_link() {
    let mut m = ibex(3);
    m.upper.insert((770, 16), 0x7204);
    let mut nic = setup(m).unwrap();
    nic.start().unwrap();
    for (status, preamble) in [(0x02, 0x1000), (0x42, 0x1000), (0x43, 0), (0x83, 0)] {
        nic.bus.between = 0x0702;
        nic.bus.write(STATUS, status);
        nic.poll(&mut Vec::new());
        assert_eq!(nic.bus.upper[&(770, 19)], 0x0100);
        assert_eq!(nic.bus.upper[&(770, 16)], 0x204 | preamble);
        assert_eq!(nic.bus.between, 0x0700);
        assert_eq!(nic.bus.read(TIPG) & 0x3ff, 8);
        let asked = nic.bus.commands.len();
        nic.poll(&mut Vec::new());
        assert_eq!(nic.bus.commands.len(), asked, "once per change");
        // The firmware holds the port at first when the cable is pulled.
        nic.bus.write(STATUS, 0);
        nic.bus.write(EXTCNF, 32);
        nic.poll(&mut Vec::new());
        assert_eq!(nic.bus.upper[&(770, 19)], 0x0100);
        nic.bus.write(EXTCNF, 0);
        nic.poll(&mut Vec::new());
        assert_eq!(nic.bus.upper[&(770, 19)], 0x4100);
        let asked = nic.bus.commands.len();
        nic.poll(&mut Vec::new());
        assert_eq!(nic.bus.commands.len(), asked);
    }
    assert!(!nic.bus.upper.contains_key(&(772, 28)));
    assert!(!nic.bus.upper.contains_key(&(776, 20)));
}
fn desktop(revision: u16) -> Model {
    let mut m = ibex(0);
    (m.phy[2], m.phy[3]) = (0x004d, 0xd040 | revision);
    (m.phy[16], m.phy[20]) = (0x0002, 0x001c);
    m
}
#[test]
fn sleep_knows_every_name() {
    let mut used: Vec<_> = (0..=u16::MAX).filter_map(name).collect();
    used.sort();
    used.dedup();
    assert_eq!(used, NAMES);
    assert!((0..=u16::MAX).all(|id| name(id).is_some() == family(id).is_some()));
    // The table of sleep must not have names of its own that can grow old.
    let sleep = include_str!("../../kernel/src/drivers/suspend.rs");
    assert!(sleep.contains("network::i219::named(") && !sleep.contains("\"Intel Ethernet Connection"));
}
#[test]
fn desktop_chips_of_2010_have_another_port() {
    for id in [0x10ef, 0x10f0] {
        assert_eq!((family(id), name(id)), (Some(Family::Ibex), Some("Intel 82578 Gigabit Ethernet")));
    }
    for revision in 0..4 {
        let nic = setup(desktop(revision)).unwrap();
        let m = &nic.bus;
        assert_eq!((m.phy[16], m.phy[20]), (0x0860, 0x0020));
        // What the port of the 82577 has in these places stays as it is.
        assert_eq!((m.phy[17], m.phy[18], m.phy[22]), (0, 0, 0));
        assert!(!m.upper.contains_key(&(769, 16)));
        assert_eq!(m.upper.get(&(769, 25)).is_some(), revision == 1);
        assert_eq!((m.phy[0], m.phy[4], m.phy[9]), (0x1200, 0x1e1, 0x200));
        assert_eq!(m.port_resets, if revision < 2 { 2 } else { 1 });
        assert_eq!((m.between, m.read(EXTCNF) & 32), (0x0700, 0));
        assert!(m.wait.get() < 200_000);
    }
    // The first port is not looked for in other generations.
    let mut wrong = desktop(2);
    wrong.family = Family::Cougar;
    assert!(setup(wrong).is_err());
    let mut hangs = desktop(2);
    hangs.port_hangs = true;
    assert!(setup(hangs).is_err());
}
#[test]
fn a_link_of_the_firmware_stays_unless_waking_blocks_reception() {
    for (before, resets) in [(0x5a24, 0), (0x5a34, 1)] {
        let mut m = desktop(2);
        m.phy[0] = 0x1140;
        m.write(STATUS, 2);
        m.upper.insert((769, 17), before);
        let nic = setup(m).unwrap();
        assert_eq!((nic.bus.port_resets, nic.bus.upper[&(769, 17)]), (resets, 0x24));
    }
}
#[test]
fn the_receiver_of_the_82578_is_emptied_after_a_new_link() {
    for (model, status, needed) in [(desktop(2), 0x83, true), (desktop(2), 0x43, false), (ibex(3), 0x83, false)] {
        let mut nic = setup(model).unwrap();
        nic.start().unwrap();
        nic.bus.write(STATUS, status);
        nic.poll(&mut Vec::new());
        for look in 1..8 {
            // The firmware uses the port at first.
            nic.bus.write(EXTCNF, if look == 4 { 32 } else { 0 });
            nic.settle();
            let done = nic.bus.upper.contains_key(&(776, 16));
            assert_eq!(done, needed && look > 4, "{status:x} {look}");
        }
        if needed {
            assert_eq!(nic.bus.upper[&(776, 16)], 0x0400);
            assert!(nic.bus.commands.iter().any(|c| *c as u16 == 0x0404));
            // Once for each link, and not after it is gone
            nic.bus.upper.remove(&(776, 16));
            (0..9).for_each(|_| nic.settle());
            nic.bus.write(STATUS, 0);
            nic.poll(&mut Vec::new());
            nic.bus.write(STATUS, status);
            nic.poll(&mut Vec::new());
            nic.settle();
            nic.bus.write(STATUS, 0);
            nic.poll(&mut Vec::new());
            (0..9).for_each(|_| nic.settle());
            assert!(!nic.bus.upper.contains_key(&(776, 16)));
        }
    }
}
#[test]
fn a_silent_phy_of_2010_is_switched_only_without_firmware() {
    for (firmware, works) in [(1 << 6, true), (0, false), (1 << 6 | 1 << 15, false)] {
        let mut m = ibex(3);
        m.write(0x5b54, firmware);
        m.silent = true;
        assert_eq!(setup(m).is_ok(), works);
    }
    let mut wrong = ibex(3);
    wrong.phy[3] = 0x92;
    assert!(setup(wrong).is_err());
}
