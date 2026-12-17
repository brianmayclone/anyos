//! VCN 3.1.2 firmware container, PSP/GPCOM staging and VCPU windows.
//! Everything here operates on CPU slices. Only the adapter owner may
//! submit a prepared frame to an initialized PSP or activate VCPU windows.
//! CRC32 guards against damage. Only the PSP authenticates the microcode.
use super::{Device, PAGE};

pub const PATH: &str = "/System/Drivers/amdgpu/vcn_3_1_2.bin";
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
const UCODE_OFFSET: usize = 256;
const STACK: usize = 128 * 1024;
const CONTEXT: usize = 512 * 1024;
pub const RUNTIME_BYTES: usize = STACK + CONTEXT + PAGE;
const LOAD_IP_FW: u32 = 6;
const FW_TYPE_VCN: u32 = 13;
const RESPONSE: usize = 864;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Length,
    Header,
    Interface,
    Crc,
    Variant,
    Address,
    Fence,
    Command,
    Psp(u32),
    Tmr,
}

#[derive(Debug)]
pub struct Image<'a> {
    pub version: u32,
    pub crc32: u32,
    /// Entire signed UC region, including its PSP envelope and signature.
    pub ucode: &'a [u8],
    pub cache_bytes: u32,
    raw: &'a [u8],
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

/// Parse the uncompressed AMD common firmware header (1.0, IP family
/// 3.0). Actual IP discovery on the target device is separately required.
pub fn parse(bytes: &[u8]) -> Result<Image<'_>, Error> {
    if !(UCODE_OFFSET + 512..=MAX_BYTES).contains(&bytes.len())
        || word(bytes, 0) as usize != bytes.len()
        || bytes.len() % 4 != 0
    {
        return Err(Error::Length);
    }
    if word(bytes, 4) != 32
        || word(bytes, 8) != 1
        || word(bytes, 12) != 3
        || word(bytes, 24) as usize != UCODE_OFFSET
        || bytes[32..UCODE_OFFSET].iter().any(|b| *b != 0)
    {
        return Err(Error::Header);
    }
    let version = word(bytes, 16);
    let ucode = &bytes[UCODE_OFFSET..];
    if word(bytes, 20) as usize != ucode.len() {
        return Err(Error::Length);
    }
    if !super::compatible_interface(version) {
        return Err(Error::Interface);
    }
    let checksum = word(bytes, 28);
    if checksum != crc32(ucode) {
        return Err(Error::Crc);
    }
    // The common header alone also accepts e.g. Beige Goby VCN 3.0.
    // These are consistency checks for the actual 3.1.2 package. The
    // word at 0x58 is an observed discriminator, not a PCI or IP ID.
    if &ucode[0x10..0x14] != b"$PS1"
        || word(ucode, 0x14) as usize != ucode.len() - 512
        || word(ucode, 0x30) != 1
        || word(ucode, 0x58) != 0x81012038
        || word(ucode, 0x60) != version
        || word(ucode, 0x6c) as usize != ucode.len()
    {
        return Err(Error::Variant);
    }
    Ok(Image {
        version,
        crc32: checksum,
        ucode,
        // The VCPU window uses the *file* size plus four bytes.
        cache_bytes: (bytes.len() + 4).next_multiple_of(PAGE) as u32,
        raw: bytes,
    })
}

/// All addresses are kernel-owned GPU MC addresses. The device owner
/// must have obtained the protected TMR range from the running PSP.
#[derive(Clone, Copy)]
pub struct Mapping {
    pub staging: u64,
    pub command: u64,
    pub fence: u64,
    pub runtime: u64,
    pub tmr: u64,
    pub tmr_bytes: u32,
}

impl Mapping {
    fn check(&self, image: &Image<'_>) -> Result<(), Error> {
        let regions = [
            (self.staging, image.staging_bytes() as u64),
            (self.command, PAGE as u64),
            (self.fence, PAGE as u64),
            (self.runtime, RUNTIME_BYTES as u64),
            (self.tmr, u64::from(self.tmr_bytes)),
        ];
        for (i, &(base, n)) in regions.iter().enumerate() {
            if base == 0
                || base % PAGE as u64 != 0
                || n % PAGE as u64 != 0
                || !base.checked_add(n).is_some_and(|end| end <= 1 << 48)
                || regions[..i]
                    .iter()
                    .any(|&(b, s)| base < b + s && b < base + n)
            {
                return Err(Error::Address);
            }
        }
        if self.tmr_bytes < image.cache_bytes {
            return Err(Error::Tmr);
        }
        Ok(())
    }
}

pub struct Prepared {
    frame: [u32; 16],
    map: Mapping,
    bytes: u32,
    cache_bytes: u32,
}

/// A 64-bit BAR and the corresponding VCPU size register in bytes.
/// All offsets for the PSP load path are zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub base: u64,
    pub bytes: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Windows {
    /// Cache 0 = authenticated TMR, 1 = VCPU stack, 2 = VCPU context.
    pub cache: [Window; 3],
    pub noncache: Window,
}

impl Image<'_> {
    pub fn staging_bytes(&self) -> usize {
        (self.raw.len() - UCODE_OFFSET).next_multiple_of(PAGE)
    }

    /// Build a local copy of the exact signed region and a single kernel
    /// GPCOM LOAD_IP_FW request. The caller allocates separate GPU buffers,
    /// zeros the fence, flushes host writes and publishes the frame under
    /// its PSP queue lock. No address or contents come from userspace.
    pub fn prepare(
        &self,
        device: Device,
        map: Mapping,
        seq: u32,
        staging: &mut [u8],
        command: &mut [u8],
    ) -> Result<Prepared, Error> {
        if device.firmware != word(self.raw, 16) || !device.compatible() {
            return Err(Error::Interface);
        }
        // Stage only bytes from the original immutable, validated image.
        let ucode = &self.raw[UCODE_OFFSET..];
        if self.cache_bytes as usize != (self.raw.len() + 4).next_multiple_of(PAGE)
            || staging.len() != self.staging_bytes()
            || command.len() != PAGE
        {
            return Err(Error::Length);
        }
        if seq == 0 {
            return Err(Error::Fence);
        }
        map.check(self)?;
        staging[..ucode.len()].copy_from_slice(ucode);
        staging[ucode.len()..].fill(0);
        // GPCOM's kernel ring uses fixed command and frame sizes. As in
        // amdgpu PSP, clear the whole page, leave RBI fields zero.
        command.fill(0);
        let write = |b: &mut [u8], off: usize, value: u32| {
            b[off..off + 4].copy_from_slice(&value.to_le_bytes())
        };
        write(command, 8, LOAD_IP_FW);
        write(command, 28, map.staging as u32);
        write(command, 32, (map.staging >> 32) as u32);
        write(command, 36, ucode.len() as u32);
        write(command, 40, FW_TYPE_VCN);
        let mut frame = [0; 16];
        frame[..6].copy_from_slice(&[
            map.command as u32,
            (map.command >> 32) as u32,
            0,
            map.fence as u32,
            (map.fence >> 32) as u32,
            seq,
        ]);
        Ok(Prepared {
            frame,
            map,
            bytes: ucode.len() as u32,
            cache_bytes: self.cache_bytes,
        })
    }
}

impl Prepared {
    pub fn frame(&self) -> &[u32; 16] {
        &self.frame
    }

    /// Call only after synchronizing the PSP's DMA writes. A timeout or
    /// mismatched fence requires retaining all GPU allocations. The owner
    /// still has to bring up the VCPU and wait for it to acknowledge boot.
    pub fn finish(self, fence: u32, command: &[u8], runtime: &mut [u8]) -> Result<Windows, Error> {
        if fence != self.frame[5] {
            return Err(Error::Fence);
        }
        if command.len() != PAGE || runtime.len() != RUNTIME_BYTES {
            return Err(Error::Length);
        }
        let map = self.map;
        if word(command, 8) != LOAD_IP_FW
            || word(command, 28) != map.staging as u32
            || word(command, 32) != (map.staging >> 32) as u32
            || word(command, 36) != self.bytes
            || word(command, 40) != FW_TYPE_VCN
        {
            return Err(Error::Command);
        }
        let status = word(command, RESPONSE);
        if status != 0 {
            return Err(Error::Psp(status));
        }
        let fw = u64::from(word(command, RESPONSE + 8))
            | (u64::from(word(command, RESPONSE + 12)) << 32);
        if fw % PAGE as u64 != 0
            || fw < map.tmr
            || !fw
                .checked_add(u64::from(self.cache_bytes))
                .is_some_and(|end| end <= map.tmr + u64::from(map.tmr_bytes))
        {
            return Err(Error::Tmr);
        }
        runtime.fill(0);
        let shared = &mut runtime[STACK + CONTEXT..];
        // VCN3 amdgpu_fw_shared. RB pointers, multi-queue, SW-ring
        // descriptor (decode SW ring disabled), SMU interface info.
        shared[..4].copy_from_slice(&0xb40u32.to_le_bytes());
        shared[88] = 2; // SMU interface for IP 3.1.2
        Ok(Windows {
            cache: [
                Window {
                    base: fw,
                    bytes: self.cache_bytes,
                },
                Window {
                    base: map.runtime,
                    bytes: STACK as u32,
                },
                Window {
                    base: map.runtime + STACK as u64,
                    bytes: CONTEXT as u32,
                },
            ],
            noncache: Window {
                base: map.runtime + (STACK + CONTEXT) as u64,
                bytes: PAGE as u32,
            },
        })
    }
}
