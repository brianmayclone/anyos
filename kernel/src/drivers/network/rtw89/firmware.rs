//! RTL8852B WCPU firmware loading, AX header version zero.
//! Reference: Linux v6.8 rtw89/fw.c, fw.h, mac.c and reg.h
//! (Realtek, GPL-2.0 OR BSD-3-Clause).
use super::pci::Transport;
use alloc::vec::Vec;

/// Check the exact bytes that will be handed to the adapter, even when
/// the firmware on the installed volume has changed since image creation.
pub(super) fn verified(image: &[u8]) -> bool {
    crate::crypto::sha256::sha256_hex(image) == include_str!("firmware.sha256").trim().as_bytes()
}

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

pub(super) fn stop(t: &mut Transport) {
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
    stop(t);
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
        stop(t);
    }
    result
}

/// Synchronous MAC command with firmware completion acknowledgement. A
/// timeout terminates the station session so a late completion cannot
/// accidentally match a later command after sequence-number wraparound.
pub(super) fn mac_command(
    t: &mut Transport,
    seq: &mut u8,
    class: u8,
    function: u8,
    payload: &[u8],
) -> bool {
    let id = *seq;
    *seq = seq.wrapping_add(1);
    let tag = 1 | (u32::from(class) << 2) | (u32::from(function) << 8);
    let mut packet = Vec::with_capacity(8 + payload.len());
    packet.extend_from_slice(&(tag | (u32::from(id) << 24)).to_le_bytes());
    packet.extend_from_slice(&((8 + payload.len()) as u32 | 0xc000).to_le_bytes());
    packet.extend_from_slice(payload);
    if !t.tx_firmware(&packet, false) {
        return false;
    }
    let start = crate::arch::x86::pit::elapsed_100ns();
    for _ in 0..20_000 {
        if let Some(packet) = t.rx_frame() {
            if packet.packet_type == 10 {
                if let Some(success) = completion(&packet.bytes, tag, id) {
                    return success;
                }
            }
        }
        if crate::arch::x86::pit::elapsed_100ns().wrapping_sub(start) >= 2_000_000 {
            break;
        }
        delay_us(10);
    }
    false
}

fn completion(packet: &[u8], tag: u32, id: u8) -> Option<bool> {
    // MAC category, INFO class, DONE_ACK function.
    if word(packet, 0)? & 0xffff != 0x0101 || word(packet, 4)? & 0x3fff != 12 {
        return None;
    }
    let ack = word(packet, 8)?;
    if ack & 0xffff != tag || (ack >> 24) as u8 != id {
        return None;
    }
    Some((ack >> 16) as u8 == 0)
}

/// Create/delete MAC ID zero as an infrastructure client.
pub(super) fn station_role(t: &mut Transport, seq: &mut u8, create: bool) -> bool {
    let mode = if create { 0u32 } else { 1 };
    mac_command(t, seq, 8, 4, &((1 << 13) | (mode << 10)).to_le_bytes())
}

/// Configure CCTL for MAC ID zero with RF path B and firmware fallback.
pub(super) fn station_cctl(t: &mut Transport, seq: &mut u8) -> bool {
    let mut words = [0u32; 17];
    words[0] = 1 << 7;
    words[6] = 2 << 16;
    words[13] = 7 << 9;
    words[14] = 0xffff << 16;
    words[15] = (3 << 18) | (0xf << 24);
    let mut payload = [0u8; 68];
    for (dst, word) in payload.chunks_exact_mut(4).zip(words) {
        dst.copy_from_slice(&word.to_le_bytes());
    }
    mac_command(t, seq, 5, 2, &payload)
}

/// Address/BSSID CAM entry 0. Open client, no installed security keys,
/// port zero and PHY zero. AID zero is used before association.
fn station_cam_payload(mac: [u8; 6], peer: [u8; 6], aid: Option<u16>, valid: bool) -> [u8; 60] {
    let mut payload = [0; 60];
    payload[6] = 0x40;
    payload[8] = u8::from(valid) | (2 << 1);
    payload[10] = mac.iter().fold(0, |hash, byte| hash ^ byte);
    payload[11] = peer.iter().fold(0, |hash, byte| hash ^ byte);
    payload[16..22].copy_from_slice(&mac);
    payload[22..28].copy_from_slice(&peer);
    payload[36..38].copy_from_slice(&aid.unwrap_or(0).to_le_bytes());
    payload[50] = 8;
    payload[52] = u8::from(valid) | (0x3f << 2);
    payload[54..60].copy_from_slice(&peer);
    payload
}

pub(super) fn station_cam(
    t: &mut Transport,
    seq: &mut u8,
    mac: [u8; 6],
    peer: [u8; 6],
    aid: Option<u16>,
    valid: bool,
) -> bool {
    mac_command(t, seq, 6, 0, &station_cam_payload(mac, peer, aid, valid))
}

pub(super) fn station_join(t: &mut Transport, seq: &mut u8, connected: bool) -> bool {
    let value = (1u32 << 26) | (2 << 24) | (u32::from(!connected) << 8);
    mac_command(t, seq, 8, 0, &value.to_le_bytes())
}

#[cfg(test)]
mod station_tests {
    use super::*;
    #[test]
    fn firmware_completion_requires_matching_command() {
        let mut packet = [0u8; 12];
        packet[..4].copy_from_slice(&0x101u32.to_le_bytes());
        packet[4..8].copy_from_slice(&12u32.to_le_bytes());
        let tag = 1 | (8 << 2) | (4 << 8);
        packet[8..12].copy_from_slice(&(tag | (5u32 << 24)).to_le_bytes());
        assert_eq!(completion(&packet, tag, 5), Some(true));
        assert_eq!(completion(&packet, tag, 6), None);
        packet[10] = 1;
        assert_eq!(completion(&packet, tag, 5), Some(false));
        assert_eq!(completion(&packet[..11], tag, 5), None);
    }
    #[test]
    fn cam_payload_has_addresses_and_aid() {
        let mac = [2, 1, 2, 3, 4, 5];
        let peer = [4, 5, 6, 7, 8, 9];
        let cam = station_cam_payload(mac, peer, Some(42), true);
        assert_eq!(&cam[16..22], &mac);
        assert_eq!(&cam[22..28], &peer);
        assert_eq!(&cam[54..60], &peer);
        assert_eq!(&cam[36..38], &42u16.to_le_bytes());
        assert_eq!(cam[8] & 1, 1);
        assert_eq!(cam[52] & 1, 1);
    }
}
