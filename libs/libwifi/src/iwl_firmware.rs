// SPDX-License-Identifier: MIT
//! Structural preflight of the Intel dual-CPU TLV files distributed with anyOS.
//! This is neither an authenticity check nor a PCI/revision match. A radio
//! backend must verify those before programming any addresses from a file.

pub const AC9260: (&str, u32) = ("iwlwifi-9260-th-b0-jf-b0-46.ucode", 46);
pub const AX200: (&str, u32) = ("iwlwifi-cc-a0-77.ucode", 77);
pub const AX201: (&str, u32) = ("iwlwifi-QuZ-a0-hr-b0-77.ucode", 77);
pub const AX201_QU_B: (&str, u32) = ("iwlwifi-Qu-b0-hr-b0-77.ucode", 77);
pub const AX201_QU_C: (&str, u32) = ("iwlwifi-Qu-c0-hr-b0-77.ucode", 77);
pub const AX201_SO: (&str, u32) = ("iwlwifi-so-a0-hr-b0-77.ucode", 77);
/// Images for the radio of the AC 9560, 9461 and 9462
pub const AC9560: (&str, u32) = ("iwlwifi-QuZ-a0-jf-b0-77.ucode", 77);
pub const AC9560_QU_B: (&str, u32) = ("iwlwifi-Qu-b0-jf-b0-77.ucode", 77);
pub const AC9560_QU_C: (&str, u32) = ("iwlwifi-Qu-c0-jf-b0-77.ucode", 77);
pub const AC9560_SO: (&str, u32) = ("iwlwifi-so-a0-jf-b0-77.ucode", 77);
pub const AX210: (&str, u32) = ("iwlwifi-ty-a0-gf-a0-77.ucode", 77);
pub const AX211: (&str, u32) = ("iwlwifi-so-a0-gf-a0-77.ucode", 77);
pub const FILES: [(&str, u32); 12] = [
    AC9260, AX200, AX201, AX201_QU_B, AX201_QU_C, AX201_SO, AX211, AX210,
    AC9560, AC9560_QU_B, AC9560_QU_C, AC9560_SO,
];

#[derive(Debug, PartialEq)]
pub struct Image {
    pub api: u32,
    pub cpu_sections: [usize; 2],
    pub paging_sections: usize,
    pub paging_size: Option<u32>,
}

fn word(buf: &[u8]) -> u32 {
    u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]])
}

/// Check the fixed header and each padded record, including unknown TLVs.
/// The section offset values 0xffffcccc and 0xaaaabbbb separate the two
/// CPUs and runtime paging data from each other.
pub fn inspect(buf: &[u8], api: u32) -> Result<Image, &'static str> {
    inspect_sections(buf, api, |_, _, _| Ok(()))
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Part {
    Cpu1,
    Cpu2,
    Paging,
}

/// Visit only the bounded payload of each runtime section, excluding
/// separators, addresses and padding. Accumulate metadata locally and
/// discard it on error. Never perform hardware I/O from the callback.
pub fn inspect_sections<'a>(
    buf: &'a [u8],
    api: u32,
    mut on_section: impl FnMut(Part, u32, &'a [u8]) -> Result<(), &'static str>,
) -> Result<Image, &'static str> {
    let (header, mut records) = buf.split_at_checked(88).ok_or("short header")?;
    if &header[..8] != b"\0\0\0\0IWL\n" {
        return Err("wrong TLV magic");
    }
    if word(&header[72..]) != api {
        return Err("unexpected API");
    }
    let mut image = Image {
        api,
        cpu_sections: [0; 2],
        paging_sections: 0,
        paging_size: None,
    };
    let mut cpus = false;
    let mut version = false;
    let mut part = 0;
    while !records.is_empty() {
        let (prefix, rest) = records.split_at_checked(8).ok_or("short TLV header")?;
        let n = word(&prefix[4..]) as usize;
        let padded = n.checked_add(3).ok_or("size overflow")? & !3;
        let (payload, tail) = rest.split_at_checked(padded).ok_or("short TLV payload")?;
        records = tail;
        match word(prefix) {
            32 => {
                if n != 4 || image.paging_size.replace(word(payload)).is_some() {
                    return Err("bad paging record");
                }
            }
            36 => {
                if version || n != 12 || word(payload) != api {
                    return Err("bad firmware version");
                }
                version = true;
            }
            27 => {
                if cpus || n != 4 || word(payload) != 2 {
                    return Err("expected two CPUs");
                }
                cpus = true;
            }
            19 => {
                if n <= 4 {
                    return Err("empty runtime section");
                }
                match word(payload) {
                    0xffffcccc if n == 8 && part == 0 => part = 1,
                    0xaaaabbbb if n == 8 && part == 1 => part = 2,
                    // Some API 46 files terminate the paging table this way.
                    0xffffcccc if n == 8 && part == 2 => part = 3,
                    0xffffcccc | 0xaaaabbbb => return Err("bad section separator"),
                    offset => {
                        offset
                            .checked_add((n - 4) as u32)
                            .ok_or("address overflow")?;
                        match part {
                            0 | 1 => image.cpu_sections[part] += 1,
                            2 => image.paging_sections += 1,
                            _ => return Err("data past end of paging table"),
                        }
                        let region = [Part::Cpu1, Part::Cpu2, Part::Paging][part];
                        on_section(region, offset, &payload[4..n])?;
                    }
                }
            }
            _ => {}
        }
    }
    if !cpus || !version || image.cpu_sections.contains(&0) {
        return Err("missing CPU image or metadata");
    }
    Ok(image)
}
