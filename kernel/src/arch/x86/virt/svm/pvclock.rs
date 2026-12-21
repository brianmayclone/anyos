//! KVM guest time pages. Version words bracket writes, including across
//! readers on other vCPUs. Never retain a guest virtual or physical pointer.
use super::super::pinned::Slots;
use crate::arch::x86::pit;

pub(super) fn now() -> u64 {
    pit::elapsed_100ns().wrapping_mul(100)
}

pub(super) fn write_wall(ram: &Slots, gpa: u64, bias: u64) -> bool {
    if gpa == 0 {
        return true;
    }
    let epoch = crate::time::unix_ms_at_boot_ms(0)
        .wrapping_mul(1_000_000)
        .wrapping_sub(bias);
    let mut page = [0u8; 12];
    page[4..8].copy_from_slice(&((epoch / 1_000_000_000) as u32).to_le_bytes());
    page[8..].copy_from_slice(&((epoch % 1_000_000_000) as u32).to_le_bytes());
    ram.publish(gpa, &mut page)
}

pub(super) fn write_time(ram: &Slots, registration: u64, offset: u64, bias: u64) -> bool {
    if registration & 1 == 0 {
        return true;
    }
    let hz = pit::tsc_hz();
    if hz == 0 {
        return false;
    }
    let mut scale = (1_000_000_000u64 << 32) / hz;
    let mut shift = 0i8;
    while scale > u32::MAX as u64 {
        scale >>= 1;
        shift += 1;
    }
    while scale != 0 && scale < 1 << 31 {
        scale <<= 1;
        shift -= 1;
    }
    if scale == 0 {
        return false;
    }
    let mut page = [0u8; 32];
    let time = now().wrapping_add(bias);
    let tsc = pit::rdtsc().wrapping_add(offset);
    page[8..16].copy_from_slice(&tsc.to_le_bytes());
    page[16..24].copy_from_slice(&time.to_le_bytes());
    page[24..28].copy_from_slice(&(scale as u32).to_le_bytes());
    page[28] = shift as u8;
    ram.publish(registration & !1, &mut page)
}

pub(super) fn is_clock(index: u32) -> bool {
    matches!(index, 0x11 | 0x12 | 0x4b56_4d00 | 0x4b56_4d01)
}
pub(super) fn access(
    ram: &Slots,
    wall: &mut u64,
    time: &mut u64,
    offset: u64,
    bias: u64,
    index: u32,
    value: Option<u64>,
) -> Option<u64> {
    let global = matches!(index, 0x11 | 0x4b56_4d00);
    let slot = if global { wall } else { time };
    if let Some(v) = value {
        if !(if global {
            write_wall(ram, v, bias)
        } else {
            write_time(ram, v, offset, bias)
        }) {
            return None;
        }
        *slot = v;
    }
    Some(*slot)
}
