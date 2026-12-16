//! Cooperative x86 vCPU scheduler. Each CPU gets a hardware control block;
//! only the selected CPU can modify the shared device model and RAM.
use super::{apic::LocalApicState, msr::MsrState, AsldError, VmInstance};
use alloc::vec::Vec;
use libavm::{AvmVcpu, AvmVm};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Processor {
    handle: u64,
    lapic: LocalApicState,
    msrs: MsrState,
    waiting_for_sipi: bool,
    pub(super) halted: bool,
}

#[cfg(not(target_os = "linux"))]
pub(super) fn create(vm: AvmVm, bsp: AvmVcpu, count: u32) -> Result<Vec<Processor>, AsldError> {
    let mut processors = Vec::with_capacity(count as usize);
    for id in 0..count {
        let handle = if id == 0 {
            bsp.raw_handle()
        } else {
            vm.create_vcpu(id)
                .map_err(|_| AsldError::BackendUnavailable("cannot create application processor"))?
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
        });
    }
    Ok(processors)
}

fn destination(icr: u32, high: u32, from: u32, to: u32) -> bool {
    match (icr >> 18) & 3 {
        1 => to == from,
        2 => true,
        3 => to != from,
        _ => (high >> 24) == to || (high >> 24) == 255,
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) fn send(vm: &mut VmInstance, icr: u32) -> Result<(), AsldError> {
    let mode = (icr >> 8) & 7;
    let vector = (icr & 255) as u8;
    for (id, cpu) in vm.processors.iter_mut().enumerate() {
        let id = id as u32;
        if !destination(icr, vm.apic.lapic.icr_high, vm.vcpu_id, id) {
            continue;
        }
        match mode {
            0 | 1 if vector >= 16 => {
                let lapic = if id == vm.vcpu_id {
                    &mut vm.apic.lapic
                } else {
                    &mut cpu.lapic
                };
                lapic.raise(vector);
            }
            5 if id != 0 && id != vm.vcpu_id && (icr & 0xc000) != 0x8000 => {
                cpu.waiting_for_sipi = true;
                cpu.lapic = LocalApicState::default();
                cpu.lapic.id = id;
                cpu.msrs = MsrState::default();
            }
            6 if cpu.waiting_for_sipi => {
                let vcpu = AvmVcpu::from_raw_handle(cpu.handle);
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
                        AsldError::BackendUnavailable("failed to start application processor")
                    })?;
                cpu.halted = false;
                cpu.waiting_for_sipi = false;
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn schedule(vm: &mut VmInstance) {
    let n = vm.processors.len();
    let current = vm.vcpu_id as usize;
    for step in 1..n {
        let next = (current + step) % n;
        if vm.processors[next].waiting_for_sipi {
            continue;
        }
        // Park outgoing CPU-local state and pick up the incoming context.
        for slot in [current, next] {
            let cpu = &mut vm.processors[slot];
            core::mem::swap(&mut vm.apic.lapic, &mut cpu.lapic);
            core::mem::swap(&mut vm.msrs, &mut cpu.msrs);
        }
        vm.vcpu_id = next as u32;
        vm.vcpu_handle = vm.processors[next].handle;
        break;
    }
}

#[test]
fn ipi_destinations() {
    assert!(destination(0x0000_0600, 0x01000000, 0, 1));
    assert!(!destination(0x0000_0600, 0x01000000, 0, 2));
    assert!(destination(0x000c_0600, 0, 0, 1));
    assert!(!destination(0x000c_0600, 0, 0, 0));
}

/// Linux direct boot bypasses the firmware, so describe the virtual
/// processors using an Intel MP 1.4 table in the E820 reserved BIOS area.
pub(super) fn write_mp(memory: &mut [u8], cpus: u32) -> Result<(), AsldError> {
    const MP: usize = 0xf0000;
    if !(1..=16).contains(&cpus) {
        return Err(AsldError::InvalidArgument("invalid MP topology"));
    }
    let page = memory
        .get_mut(MP..MP + 4096)
        .ok_or(AsldError::InvalidState("no MP table space"))?;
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
