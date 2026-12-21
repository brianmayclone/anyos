//! CP and dual-pipe scheduler firmware for an exclusively owned GC11.
//! Pins cover the tested revisions from linux-firmware 217ca6e4.
//! Neither CRC nor file identity substitutes for PSP authentication.
use super::{super::radeon::Inventory, Rs64};

pub struct File {
    pub path: &'static str,
    pub size: usize,
    digest: &'static [u8; 64],
}

pub struct Set {
    pub files: [File; 3],
    rs64: bool,
}

macro_rules! file {
    ($name:literal,$size:literal,$digest:literal) => {
        File {
            path: concat!("/System/Drivers/amdgpu/", $name),
            size: $size,
            digest: $digest,
        }
    };
}

pub fn select(device: Inventory) -> Option<Set> {
    let (rs64, files) = match device.graphics().gc {
        (11, 0, 0) => (
            true,
            [
                file!(
                    "gc_11_0_0_mec.bin",
                    406528,
                    b"da5903d0d11566f4c808a8b9e8f7abba0a86959610e5f598d508ebd15d1d3ee8"
                ),
                file!(
                    "gc_11_0_0_mes_2.bin",
                    259568,
                    b"39d50ac30578ff76c3e13ffaa4d715510955ba6596521fd97f8df9dff3fa200d"
                ),
                file!(
                    "gc_11_0_0_mes1.bin",
                    218240,
                    b"dc2bc49fe29acaa42be2a7d0559fbbd4bcef13add524589fd2594e23117733df"
                ),
            ],
        ),
        (11, 0, 1) => (
            false,
            [
                file!(
                    "gc_11_0_1_mec.bin",
                    268160,
                    b"505ae64eccb2e4b4751fe18ec1b584e1f6b4c81d0f5ec089afbcf378cad59711"
                ),
                file!(
                    "gc_11_0_1_mes_2.bin",
                    263616,
                    b"c0d012d71fac7a52d1a6a1c43565311a2148d53259eb946c99284fe9a9cb2b5d"
                ),
                file!(
                    "gc_11_0_1_mes1.bin",
                    235312,
                    b"b081234c2b35d65c69f73a384f983b4f361639e0872d8f0dc9e804885e872ccd"
                ),
            ],
        ),
        (11, 0, 2) => (
            true,
            [
                file!(
                    "gc_11_0_2_mec.bin",
                    406528,
                    b"8add295f01399a6d78d062dff79961308d5d517eeecedc40abeed25003e6aab0"
                ),
                file!(
                    "gc_11_0_2_mes_2.bin",
                    259568,
                    b"6c6cfb44204e59da4aeff27de100513daf1c91a0a574a29fa1210d38ec1b5394"
                ),
                file!(
                    "gc_11_0_2_mes1.bin",
                    218560,
                    b"68f445a944c0b7322d7ac023719bb1306aee04f472a61bef7cd53ca634ff0842"
                ),
            ],
        ),
        (11, 0, 3) => (
            true,
            [
                file!(
                    "gc_11_0_3_mec.bin",
                    406528,
                    b"38d7ae265b790071790f6042dddfc6e9d006cfece81885d16c287c447ed5e2bc"
                ),
                file!(
                    "gc_11_0_3_mes_2.bin",
                    259632,
                    b"53ef1b7eef86ff414e97b6a7540b0d5aa879613b25841540569ed456954b3be6"
                ),
                file!(
                    "gc_11_0_3_mes1.bin",
                    220544,
                    b"476aa4d1ab7d6b2402afa753815c1601577d7743cd9f7f416c5d7fb38eedb7dd"
                ),
            ],
        ),
        (11, 0, 4) => (
            false,
            [
                file!(
                    "gc_11_0_4_mec.bin",
                    268160,
                    b"5d89cf6b60354f3746c2cbd1ff0cb1a741556ca20d72745242cb69b553d0985c"
                ),
                file!(
                    "gc_11_0_4_mes_2.bin",
                    256704,
                    b"b8ac5057a1950da1be3447c1ec1495233759bd9dc383e07a19895fb630b3616a"
                ),
                file!(
                    "gc_11_0_4_mes1.bin",
                    234640,
                    b"610a8620a3797e59e13e60a584a95a2e0e24a0acc78fb8f18b2d1f19cf841d74"
                ),
            ],
        ),
        (11, 5, 0) => (
            false,
            [
                file!(
                    "gc_11_5_0_mec.bin",
                    268160,
                    b"8828b3243a712bb90882df236957128c81297f629a30cab6bb96c1f8c8a1c841"
                ),
                file!(
                    "gc_11_5_0_mes_2.bin",
                    257184,
                    b"490535276cbcf0a01b9a4518450922441df1a31eb47e799d4103435a74d04865"
                ),
                file!(
                    "gc_11_5_0_mes1.bin",
                    238128,
                    b"760ec45f7d98f2337c5580c22df262268efaba581fb43aac3cd476ea0f6af306"
                ),
            ],
        ),
        (11, 5, 1) => (
            false,
            [
                file!(
                    "gc_11_5_1_mec.bin",
                    268160,
                    b"36eb061b52425e598bcb7906bb4c81f0ba87247d3351878c5d3b3311907ca9a9"
                ),
                file!(
                    "gc_11_5_1_mes_2.bin",
                    257440,
                    b"762addfa20ff22e7e4d470626b5036f876acb48717314bd51b4cbb349149615d"
                ),
                file!(
                    "gc_11_5_1_mes1.bin",
                    238320,
                    b"30fe0818d9a98196abef87b132c7432f552863f8313f86a7adc871dec36f5f9a"
                ),
            ],
        ),
        (11, 5, 2) => (
            false,
            [
                file!(
                    "gc_11_5_2_mec.bin",
                    268160,
                    b"594994940271585362d8f879f4082f737c608a89b98e985dfa8a39d0fdff0b7d"
                ),
                file!(
                    "gc_11_5_2_mes_2.bin",
                    259504,
                    b"d2b5beee98b7424f3fae24d1412844b8e3abe3e8eb3015c818252641355dbb70"
                ),
                file!(
                    "gc_11_5_2_mes1.bin",
                    237776,
                    b"09cabb2b62bf10e72de59576f0e1f823beb521d65a6c163526191391dc58f966"
                ),
            ],
        ),
        _ => return None,
    };
    Some(Set { rs64, files })
}

/// Slices remain borrowed until the caller has reserved disjoint PSP
/// destinations. For v1 MEC the second slice is the jump table, not data
/// to append to the instruction payload. No header reaches a GPU buffer.
pub struct Parts<'a> {
    pub instructions: &'a [u8],
    pub extra: &'a [u8],
}

impl Set {
    pub fn parse<'a>(
        &self,
        index: usize,
        image: &'a [u8],
        digest: fn(&[u8]) -> [u8; 64],
    ) -> Option<Parts<'a>> {
        let file = self.files.get(index)?;
        if image.len() != file.size || digest(image) != *file.digest {
            return None;
        }
        if index == 0 && self.rs64 {
            let code = Rs64::parse(image)?;
            return Some(Parts {
                instructions: code.instructions,
                extra: code.data,
            });
        }
        // This pinned Navi 33 KIQ image undercounts the aggregate
        // payload by 512 bytes. Both explicit sections are contiguous
        // and reach the exact file end, covered by the CRC and file pin.
        let adjustment = if file.path.ends_with("/gc_11_0_2_mes1.bin") {
            512
        } else {
            0
        };
        split_v1(image, index != 0, adjustment)
    }
}

/// The scheduler uses byte offsets, the APU MEC jump table uses words.
/// Validate the full layout before deriving slices from either header.
fn split_v1(image: &[u8], scheduler: bool, adjustment: u32) -> Option<Parts<'_>> {
    if !(256..=4 * 1024 * 1024).contains(&image.len()) {
        return None;
    }
    let word = |i: usize| u32::from_le_bytes(image[i * 4..i * 4 + 4].try_into().unwrap());
    if word(0) as usize != image.len()
        || word(2) != 1
        || word(3) != 11
        || word(5).checked_add(adjustment)? as usize != image.len() - 256
        || word(6) != 256
    {
        return None;
    }
    let (code, extra) = if scheduler {
        if word(1) != 72
            || word(10) != 256
            || word(12) != 0x20000
            || word(14) != 0xf0005000
            || word(15) != u32::MAX
            || word(16) != 0xf0100000
            || word(17) != u32::MAX
            || word(9).checked_add(256)? != word(13)
        {
            return None;
        }
        (word(9), word(12))
    } else {
        if word(1) != 44 || word(4) == 0 || word(8) == 0 {
            return None;
        }
        (word(9).checked_mul(4)?, word(10).checked_mul(4)?)
    };
    if code == 0
        || code & 3 != 0
        || extra == 0
        || code.checked_add(extra)? as usize != image.len() - 256
        || !super::super::valid_crc(image, word(7))
    {
        return None;
    }
    let (instructions, extra) = image[256..].split_at(code as usize);
    Some(Parts {
        instructions,
        extra,
    })
}
