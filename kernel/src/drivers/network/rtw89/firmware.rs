//! RTL8852B WCPU firmware loading, AX header version zero.
//! Reference: Linux v6.8 rtw89/fw.c, fw.h, mac.c and reg.h
//! (Realtek, GPL-2.0 OR BSD-3-Clause).
use super::pci::Transport;
use alloc::vec::Vec;

const PART_SIZE: usize = 2020;
const FW_CONTROL: u32 = 0x01e0;
const PLATFORM_ENABLE: u32 = 0x0088;
const SYS_CLK_CTRL: u32 = 0x0008;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirmwareError {
    InvalidImage,
    NoMatchingCut,
    HeaderVersion,
    Transport,
    Timeout,
    Checksum,
    Security,
    ChipCut,
}

pub struct Image<'a> {
    pub header: &'a [u8],
    pub sections: Vec<&'a [u8]>,
}

fn word(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?,
    ))
}

// RTL8852B prefers the CE production firmware over normal production firmware.
fn select(image: &[u8], cut: u8) -> Result<&[u8], FirmwareError> {
    if image.first() != Some(&0xff) {
        return Ok(image);
    }
    let count = usize::from(*image.get(1).ok_or(FirmwareError::InvalidImage)?);
    let table_end = 16 + count * 16;
    if count == 0 || table_end > image.len() {
        return Err(FirmwareError::InvalidImage);
    }
    let mut normal = None;
    let mut ce = None;
    for entry in image[16..table_end].chunks_exact(16) {
        let offset = word(entry, 4).unwrap() as usize;
        let length = word(entry, 8).unwrap() as usize;
        let data = image
            .get(
                offset
                    ..offset
                        .checked_add(length)
                        .ok_or(FirmwareError::InvalidImage)?,
            )
            .filter(|s| offset >= table_end && !s.is_empty())
            .ok_or(FirmwareError::InvalidImage)?;
        if entry[0] != cut || entry[2] != 0 {
            continue;
        }
        let slot = match entry[1] {
            1 => &mut normal,
            5 => &mut ce,
            _ => continue,
        };
        if slot.replace(data).is_some() {
            return Err(FirmwareError::InvalidImage);
        }
    }
    ce.or(normal).ok_or(FirmwareError::NoMatchingCut)
}

pub fn parse(image: &[u8], cut: u8) -> Result<Image<'_>, FirmwareError> {
    let data = select(image, cut)?;
    let w3 = word(data, 12).ok_or(FirmwareError::InvalidImage)?;
    let w6 = word(data, 24).ok_or(FirmwareError::InvalidImage)?;
    let w7 = word(data, 28).ok_or(FirmwareError::InvalidImage)?;
    if w3 >> 24 != 0 {
        return Err(FirmwareError::HeaderVersion);
    }
    let count = ((w6 >> 8) & 0xff) as usize;
    let base_header = 32 + count * 16;
    if count == 0 || count > 10 || base_header > data.len() {
        return Err(FirmwareError::InvalidImage);
    }
    let mut position = base_header;
    if w7 & (1 << 16) != 0 {
        position = ((w3 >> 16) & 0xff) as usize;
        if position < base_header + 8
            || position > data.len()
            || word(data, base_header) != Some((position - base_header) as u32)
        {
            return Err(FirmwareError::InvalidImage);
        }
    }
    let mut signatures = 0usize;
    let mut sections = Vec::with_capacity(count);
    for section in data[32..base_header].chunks_exact(16) {
        let descriptor = word(section, 4).unwrap();
        let mut length = (descriptor & 0x00ff_ffff) as usize;
        if descriptor & (1 << 28) != 0 {
            length += 8;
        }
        if (descriptor >> 24) & 15 == 9 {
            let count = word(section, 8).unwrap() as usize;
            signatures = signatures
                .checked_add(count.checked_mul(512).ok_or(FirmwareError::InvalidImage)?)
                .ok_or(FirmwareError::InvalidImage)?;
        }
        let end = position
            .checked_add(length)
            .ok_or(FirmwareError::InvalidImage)?;
        sections.push(
            data.get(position..end)
                .filter(|s| !s.is_empty())
                .ok_or(FirmwareError::InvalidImage)?,
        );
        position = end;
    }
    if position.checked_add(signatures) != Some(data.len()) {
        return Err(FirmwareError::InvalidImage);
    }
    Ok(Image {
        header: &data[..base_header],
        sections,
    })
}

pub(super) fn delay_us(us: u64) {
    let start = crate::arch::x86::pit::elapsed_100ns();
    for _ in 0..us.saturating_mul(1000).max(1) {
        if crate::arch::x86::pit::elapsed_100ns().wrapping_sub(start) >= us * 10 {
            return;
        }
        core::hint::spin_loop();
    }
}

fn update(t: &mut Transport, register: u32, clear: u32, set: u32) {
    let value = t.read32(register);
    t.write32(register, (value & !clear) | set);
}

fn disable_cpu(t: &mut Transport) {
    update(t, PLATFORM_ENABLE, 2, 0);
    update(t, FW_CONTROL, 7, 0);
    update(t, SYS_CLK_CTRL, 1 << 14, 0);
    // Reset the RTL8852B APB watchdog wrapper and WCPU platform.
    update(t, PLATFORM_ENABLE, 4, 0);
    update(t, PLATFORM_ENABLE, 0, 4);
    update(t, PLATFORM_ENABLE, 1, 0);
    update(t, PLATFORM_ENABLE, 0, 1);
}

fn enable_cpu(t: &mut Transport) {
    for reg in [0x01f4, 0x01f8, 0x0160, 0x0164, 0x0168, 0x016c] {
        t.write32(reg, 0);
    }
    update(t, SYS_CLK_CTRL, 0, 1 << 14);
    update(t, FW_CONTROL, 0xe7, 1);
    update(t, 0x0c00, 3 << 16, 2 << 16);
    let boot_reason = t.read16(0x01e6) & !7;
    t.write16(0x01e6, boot_reason);
    update(t, PLATFORM_ENABLE, 0, 2);
}

fn wait(t: &Transport, ready: impl Fn(u8) -> bool) -> Result<(), FirmwareError> {
    for _ in 0..40_000 {
        let status = t.read8(FW_CONTROL);
        if status == 0xff {
            return Err(FirmwareError::Transport);
        }
        match status >> 5 {
            2 => return Err(FirmwareError::Checksum),
            3 => return Err(FirmwareError::Security),
            4 => return Err(FirmwareError::ChipCut),
            _ => {}
        }
        if ready(status) {
            return Ok(());
        }
        delay_us(10);
    }
    Err(FirmwareError::Timeout)
}

/// Download through the enabled H2C/FWDL PCI ring. The MAC must be powered
/// and its packet buffers initialized before starting the WCPU.
pub fn download(t: &mut Transport, firmware: &[u8], cut: u8) -> Result<(), FirmwareError> {
    let image = parse(firmware, cut)?;
    disable_cpu(t);
    enable_cpu(t);
    let result = (|| {
        wait(t, |v| v & 2 != 0)?;
        let total = image.header.len() + 8;
        let mut packet = Vec::with_capacity(total);
        packet.extend_from_slice(&13u32.to_le_bytes()); // MAC category, FWDL class, header function
        packet.extend_from_slice(&(total as u32).to_le_bytes());
        packet.extend_from_slice(image.header);
        packet[36..38].copy_from_slice(&(PART_SIZE as u16).to_le_bytes());
        if !t.tx_firmware(&packet, false) {
            return Err(FirmwareError::Transport);
        }
        wait(t, |v| v & 4 != 0)?;
        t.write32(0x0160, 0);
        t.write32(0x0164, 0);
        for section in image.sections {
            for chunk in section.chunks(PART_SIZE) {
                if !t.tx_firmware(chunk, true) {
                    return Err(FirmwareError::Transport);
                }
            }
        }
        delay_us(5000);
        wait(t, |v| v >> 5 == 7)
    })();
    if result.is_err() {
        disable_cpu(t);
    }
    result
}
