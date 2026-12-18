//! Relay counted UTF-16 to the caller's own native window. Only copy
//! validated values and bytes in either direction, never pass PE addresses.
use super::*;

pub(super) fn run(surface: &Surface, window: u32, regs: &SyscallRegs) -> Option<u64> {
    let count = usize::try_from(regs.r8).ok()?;
    if !(1..=4096).contains(&count) {
        return None;
    }
    let bytes = helpers::copy_user_bytes(regs.rdx, count * 2, 8192)?;
    let units = bytes
        .chunks_exact(2)
        .map(|p| u16::from_le_bytes([p[0], p[1]]));
    let text: String = char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    let narrow = scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
    let header = if narrow { 28 } else { 32 };
    let packet = helpers::copy_user_bytes(regs.r9, header, 32)?;
    let field = |i: usize| u32::from_le_bytes(packet[4 * i..4 * i + 4].try_into().unwrap());
    let args: [u32; 6] = core::array::from_fn(field);
    let [flags, size, w, h, top, rows] = args;
    let dst = if narrow {
        field(6) as u64
    } else {
        u64::from_le_bytes(packet[24..32].try_into().ok()?)
    };
    let n = w.checked_mul(rows)? as usize;
    if !(1..=256).contains(&size)
        || w > 8192
        || h > 8192
        || top.checked_add(rows)? > h
        || n > TEXT_CAP
        || (flags & 0x400 == 0) != (n != 0)
    {
        return None;
    }
    if request(surface, window, DRAW_TEXT, &args, &text)? != 1 {
        return None;
    }
    let cmd = &surface.command;
    if n > 0 {
        let mut buf = alloc::vec![0; n];
        let mask = cmd.read_bytes(&mut buf)?;
        if mask.len() != n || !helpers::copy_to_user_bytes(dst, mask, TEXT_CAP) {
            return None;
        }
    }
    let [width, height, bottom, ..] = cmd.args();
    if width > 1 << 24 || height > 1 << 24 || bottom > 1 << 24 {
        return None;
    }
    let out = [
        width.to_le_bytes(),
        height.to_le_bytes(),
        bottom.to_le_bytes(),
    ]
    .concat();
    helpers::copy_to_user_bytes(regs.r9.checked_add(header as u64)?, &out, 12).then_some(1)
}
