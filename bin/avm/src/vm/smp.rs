//! Processors of a guest. Each one gets a hardware control block. Only the
//! selected one modifies the shared device model. They take turns, or run at the
//! same time, see `crew`.
use super::{apic::{LocalApicState, LOGICAL_DESTINATION}, msr::MsrState, VmError, VmInstance};
use alloc::vec::Vec;
use libavm::{AvmVcpu, AvmVm};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Processor {
    handle: u64,
    lapic: LocalApicState,
    msrs: MsrState,
    waiting_for_sipi: bool,
    pub(super) halted: bool,
    /// Another CPU sent an interrupt that cannot be disabled. Windows stops the
    /// other processors this way before it restarts.
    nmi: bool,
    /// Where another CPU wants it to start. It does so by itself, because it may
    /// still execute the guest at that moment.
    start: Option<u8>,
    /// See `take_news`.
    news: bool,
}

#[cfg(not(target_os = "linux"))]
pub(super) fn create(vm: AvmVm, bsp: AvmVcpu, count: u32) -> Result<Vec<Processor>, VmError> {
    let mut processors = Vec::with_capacity(count as usize);
    for id in 0..count {
        let handle = if id == 0 {
            bsp.raw_handle()
        } else {
            vm.create_vcpu(id)
                .map_err(|_| VmError::BackendUnavailable("cannot create application processor"))?
                .raw_handle()
        };
        let mut lapic = LocalApicState::default();
        lapic.id = id;
        processors.push(Processor {
            halted: false,
            handle,
            lapic,
            msrs: MsrState::default(),
            waiting_for_sipi: id != 0,
            nmi: false,
            start: None,
            news: false,
        });
    }
    Ok(processors)
}

fn destination(icr: u32, high: u32, from: u32, to: &LocalApicState) -> bool {
    match (icr >> 18) & 3 {
        1 => to.id == from,
        2 => true,
        3 => to.id != from,
        _ => to.addressed((high >> 24) as u8, icr & LOGICAL_DESTINATION != 0),
    }
}

/// The current CPU's LAPIC lives in ApicState while the others are parked
/// in Processor. Queue the edge even when IF is clear or the target is halted.
pub(super) fn route_device(
    current: usize,
    active: &mut LocalApicState,
    processors: &mut [Processor],
    route: super::apic::IoApicRedirectionEntry,
) -> bool {
    let mut best = None;
    let mut delivered = false;
    for (id, cpu) in processors.iter_mut().enumerate() {
        if cpu.waiting_for_sipi {
            continue;
        }
        let lapic = if id == current {
            &mut *active
        } else {
            &mut cpu.lapic
        };
        if !route.targets(lapic) || route.awaiting_eoi(lapic) {
            continue;
        }
        if route.lowest_priority() {
            let candidate = (lapic.priority(), id);
            if best.is_none_or(|old| candidate < old) {
                best = Some(candidate);
            }
        } else {
            lapic.raise(route.vector());
            delivered = true;
        }
    }
    if let Some((_, id)) = best {
        let lapic = if id == current {
            active
        } else {
            &mut processors[id].lapic
        };
        lapic.raise(route.vector());
        delivered = true;
    }
    delivered
}

/// An interrupt message that a device wrote to `address`.
#[cfg(not(target_os = "linux"))]
pub(super) fn message(vm: &mut VmInstance, address: u32, data: u32) {
    let (target, logical, vector) = ((address >> 12) as u8, address & 4 != 0, data as u8);
    if address >> 20 != 0xfee || vector < 16 {
        return;
    }
    for (id, cpu) in vm.processors.iter_mut().enumerate() {
        let lapic = if id as u32 == vm.vcpu_id {
            &mut vm.apic.lapic
        } else {
            &mut cpu.lapic
        };
        if cpu.waiting_for_sipi || !lapic.addressed(target, logical) {
            continue;
        }
        lapic.raise(vector);
        // Lowest priority: exactly one of the processors gets it.
        if (data >> 8) & 7 == 1 {
            break;
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) fn send(vm: &mut VmInstance, icr: u32) -> Result<(), VmError> {
    let mode = (icr >> 8) & 7;
    let vector = (icr & 255) as u8;
    let high = vm.apic.lapic.icr_high;
    for (id, cpu) in vm.processors.iter_mut().enumerate() {
        let id = id as u32;
        let lapic = if id == vm.vcpu_id {
            &mut vm.apic.lapic
        } else {
            &mut cpu.lapic
        };
        if !destination(icr, high, vm.vcpu_id, lapic) {
            continue;
        }
        if id != vm.vcpu_id {
            // The sender often waits for the answer.
            vm.turn.end();
        }
        match mode {
            0 | 1 if vector >= 16 && !cpu.waiting_for_sipi => {
                lapic.raise(vector);
                // Lowest priority: exactly one of the processors gets it.
                if mode == 1 {
                    break;
                }
            }
            4 => cpu.interrupt_always(),
            5 if id != 0 && id != vm.vcpu_id && (icr & 0xc000) != 0x8000 => {
                cpu.waiting_for_sipi = true;
                cpu.nmi = false;
                cpu.start = None;
                cpu.news = true;
                cpu.lapic = LocalApicState::default();
                cpu.lapic.id = id;
                cpu.msrs = MsrState::default();
            }
            6 if cpu.waiting_for_sipi => {
                cpu.start = Some(vector);
                cpu.news = true;
                cpu.halted = false;
                cpu.waiting_for_sipi = false;
            }
            _ => {}
        }
    }
    Ok(())
}

impl Processor {
    pub(super) fn vcpu(&self) -> AvmVcpu {
        AvmVcpu::from_raw_handle(self.handle)
    }

    fn interrupt_always(&mut self) {
        // A processor that waits for its start ignores it.
        self.nmi = !self.waiting_for_sipi;
        self.news = true;
    }

    /// Whether something came up for it since the last call: an interrupt, its
    /// start or its reset.
    pub(super) fn take_news(&mut self) -> bool {
        core::mem::take(&mut self.news) | self.lapic.take_news()
    }

    /// Another CPU has reset it. What it did meanwhile does not count.
    pub(super) fn restarted(&self) -> bool {
        self.waiting_for_sipi || self.start.is_some()
    }

    pub(super) fn has_nmi(&self) -> bool {
        self.nmi
    }

    /// Takes the pending interrupt that cannot be disabled.
    pub(super) fn take_nmi(&mut self) -> bool {
        core::mem::take(&mut self.nmi)
    }

    /// False until the guest has started it.
    pub(super) fn online(&self) -> bool {
        !self.waiting_for_sipi
    }
}

/// A CPU keeps its turn over many exits. An interrupt handler that talks to
/// a slow device would otherwise wait a full time slice of every other CPU for
/// each access, and never finish before the next interrupt is due.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Turn {
    over: bool,
    started_ms: u32,
}

impl Turn {
    /// The CPU sleeps, waits or has used the time up to a host interrupt.
    pub(super) fn end(&mut self) {
        self.over = true;
    }

    fn next(&mut self, now_ms: u32) -> bool {
        let over = self.over || now_ms != self.started_ms;
        if over {
            *self = Self { over: false, started_ms: now_ms };
        }
        over
    }
}

#[test]
fn a_turn_spans_exits() {
    let mut turn = Turn::default();
    assert!(turn.next(5));
    assert!(!turn.next(5));
    turn.end();
    assert!(turn.next(5));
    assert!(!turn.next(5));
    assert!(turn.next(6));
}

pub(super) fn schedule(vm: &mut VmInstance, now_ms: u32) {
    if !vm.turn.next(now_ms) {
        return;
    }
    let n = vm.processors.len();
    let current = vm.vcpu_id as usize;
    let next = (1..n).map(|step| (current + step) % n).find(|&i| !vm.processors[i].waiting_for_sipi);
    if let Some(next) = next {
        select(vm, next);
    }
}

/// Carry out the start of the selected CPU that another one has asked for.
#[cfg(not(target_os = "linux"))]
pub(super) fn start(vm: &mut VmInstance) -> Result<(), VmError> {
    let Some(vector) = vm.processors[vm.vcpu_id as usize].start.take() else { return Ok(()) };
    let vcpu = AvmVcpu::from_raw_handle(vm.vcpu_handle);
    let mut s = super::bootstrap::seabios_sregs(&crate::boot::SeaBiosLayout {
        firmware_addr: 0,
        firmware_size: 0,
        reset_vector: crate::boot::SEABIOS_RESET_VECTOR,
    });
    s.cs_selector = (vector as u16) << 8;
    s.cs_base = (vector as u64) << 12;
    s.rip = 0;
    vcpu.set_sregs(&s)
        .and_then(|_| vcpu.set_regs(&Default::default()))
        .and_then(|_| vcpu.resume())
        .map_err(|_| {
            VmError::BackendUnavailable("failed to start application processor")
        })?;
    Ok(())
}

/// Make `next` the CPU that runs.
pub(super) fn select(vm: &mut VmInstance, next: usize) {
    let current = vm.vcpu_id as usize;
    if next != current {
        // Park outgoing CPU-local state and pick up the incoming context.
        for slot in [current, next] {
            let cpu = &mut vm.processors[slot];
            core::mem::swap(&mut vm.apic.lapic, &mut cpu.lapic);
            core::mem::swap(&mut vm.msrs, &mut cpu.msrs);
        }
        vm.vcpu_id = next as u32;
        vm.vcpu_handle = vm.processors[next].handle;
    }
}

#[test]
fn ioapic_edges_follow_parked_and_active_cpus() {
    use super::{apic::*, exit_reason, VmExitInfo};
    let mut apic = ApicState::default();
    let mut cpus = [0, 1].map(|id| {
        let mut lapic = LocalApicState::default();
        lapic.id = id;
        Processor {
            handle: id as u64,
            lapic,
            msrs: MsrState::default(),
            waiting_for_sipi: false,
            halted: true,
            nmi: false,
            start: None,
            news: false,
        }
    });
    let mut write = |address, value| {
        apic_mmio_action(
            &mut apic,
            &VmExitInfo {
                reason: exit_reason::EPT_VIOLATION,
                guest_phys_addr: address,
                io_data: value,
                access_size: 4,
                ..Default::default()
            },
        )
        .unwrap();
    };
    // Linux may steer the ATAPI IRQ 15 to the application processor.
    write(IOAPIC_MMIO_BASE, 0x2f);
    write(IOAPIC_MMIO_BASE + 0x10, 1 << 24);
    write(IOAPIC_MMIO_BASE, 0x2e);
    write(IOAPIC_MMIO_BASE + 0x10, 0x23);
    let route = apic.route(15).unwrap();
    cpus[1].waiting_for_sipi = true;
    assert!(!route_device(0, &mut apic.lapic, &mut cpus, route));
    cpus[1].waiting_for_sipi = false;
    assert!(route_device(0, &mut apic.lapic, &mut cpus, route));
    assert_eq!(apic.lapic.pending_ipi(), None);
    assert_eq!(cpus[1].lapic.pending_ipi(), Some(0x23));
    core::mem::swap(&mut cpus[1].lapic, &mut apic.lapic);
    apic.lapic.accept(0x23);
    assert!(route_device(1, &mut apic.lapic, &mut cpus, route));
    assert_eq!(apic.lapic.pending_ipi(), Some(0x23));
    assert_eq!(cpus[1].lapic.pending_ipi(), None);
    // Two of them before the CPU runs count as one.
    cpus[1].interrupt_always();
    cpus[1].interrupt_always();
    assert!(cpus[1].take_nmi() && !cpus[1].take_nmi());
    assert!(cpus[1].take_news() && !cpus[1].take_news());
    assert!(!cpus[1].restarted());
    cpus[1].waiting_for_sipi = true;
    cpus[1].interrupt_always();
    assert!(!cpus[1].take_nmi());
    assert!(cpus[1].restarted());
    cpus[1].waiting_for_sipi = false;
    cpus[1].start = Some(8);
    assert!(cpus[1].online() && cpus[1].restarted());
}

#[test]
fn ipi_destinations() {
    let cpu = |id, logical| LocalApicState::with_ids(id, logical);
    assert!(destination(0x0000_0600, 0x01000000, 0, &cpu(1, 2)));
    assert!(!destination(0x0000_0600, 0x01000000, 0, &cpu(2, 4)));
    assert!(destination(0x000c_0600, 0, 0, &cpu(1, 2)));
    assert!(!destination(0x000c_0600, 0, 0, &cpu(0, 1)));
    // Windows names processors by a mask: 2 is the second one, not the third.
    assert!(destination(0x0000_0830, 0x02000000, 0, &cpu(1, 2)));
    assert!(!destination(0x0000_0830, 0x02000000, 0, &cpu(2, 4)));
    assert!(!destination(0x0000_0830, 0x01000000, 0, &cpu(1, 2)));
    for id in 0..3 {
        assert_eq!(destination(0x0000_0830, 0x05000000, 1, &cpu(id, 1 << id)), id != 1);
        assert!(destination(0x0000_0830, 0xff000000, 1, &cpu(id, 1 << id)));
    }
}

/// Linux direct boot bypasses the firmware, so describe the virtual
/// processors using an Intel MP 1.4 table in the E820 reserved BIOS area.
pub(super) fn write_mp(memory: &mut [u8], cpus: u32) -> Result<(), VmError> {
    const MP: usize = 0xf0000;
    if !(1..=16).contains(&cpus) {
        return Err(VmError::InvalidArgument("invalid MP topology"));
    }
    let page = memory
        .get_mut(MP..MP + 4096)
        .ok_or(VmError::InvalidState("no MP table space"))?;
    page.fill(0);
    page[..4].copy_from_slice(b"_MP_");
    page[4..8].copy_from_slice(&((MP + 16) as u32).to_le_bytes());
    page[8] = 1;
    page[9] = 4;
    page[10] = checksum(&page[..16]);
    let table = &mut page[16..];
    table[..4].copy_from_slice(b"PCMP");
    table[6] = 4;
    table[8..16].copy_from_slice(b"ANYOS   ");
    table[16..28].copy_from_slice(b"AVM X86     ");
    table[36..40].copy_from_slice(&0xfee00000u32.to_le_bytes());
    let mut at = 44;
    for id in 0..cpus {
        table[at..at + 4].copy_from_slice(&[0, id as u8, 0x14, if id == 0 { 3 } else { 1 }]);
        table[at + 4..at + 8].copy_from_slice(&0x600u32.to_le_bytes());
        table[at + 8..at + 12].copy_from_slice(&0x0000_0201u32.to_le_bytes());
        at += 20;
    }
    let io = cpus as u8;
    table[at..at + 8].copy_from_slice(b"\x01\x00ISA   ");
    at += 8;
    table[at..at + 8].copy_from_slice(&[2, io, 0x11, 1, 0, 0, 0xc0, 0xfe]);
    at += 8;
    for irq in 0..16 {
        if irq == 2 {
            continue;
        }
        table[at..at + 8].copy_from_slice(&[
            3,
            0,
            0,
            0,
            0,
            irq,
            io,
            if irq == 0 { 2 } else { irq },
        ]);
        at += 8;
    }
    table[at..at + 8].copy_from_slice(&[4, 3, 0, 0, 0, 0, 0xff, 0]);
    at += 8;
    table[at..at + 8].copy_from_slice(&[4, 1, 0, 0, 0, 0, 0xff, 1]);
    at += 8;
    table[4..6].copy_from_slice(&(at as u16).to_le_bytes());
    table[34..36].copy_from_slice(&((cpus + 19) as u16).to_le_bytes());
    table[7] = checksum(&table[..at]);
    Ok(())
}
fn checksum(data: &[u8]) -> u8 {
    data.iter().fold(0u8, |a, &b| a.wrapping_sub(b))
}

#[test]
fn mp_layout() {
    let mut data = alloc::vec![0;0x100000];
    for n in [1, 2, 16] {
        write_mp(&mut data, n).unwrap();
        assert_eq!(checksum(&data[0xf0000..0xf0010]), 0);
        let table = &data[0xf0010..];
        let len = u16::from_le_bytes([table[4], table[5]]) as usize;
        assert_eq!(len, 44 + n as usize * 20 + 19 * 8);
        assert_eq!(checksum(&table[..len]), 0);
        for id in 0..n as usize {
            assert_eq!(table[45 + id * 20], id as u8);
        }
    }
}
