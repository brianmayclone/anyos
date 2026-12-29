// Built into the x86-64 kernel as nvidia_fb::identity.
//! Read-only GeForce inventory. PCI selects a possible chip, not a queue
//! implementation. BAR0 BOOT0 must independently confirm the die.
//! See docs/gpu-generations.md for the register sources.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Framebuffer {
    Maxwell,
    Encoded,
    Mib,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Chip {
    pub name: &'static str,
    boot_id: u32,
    memory: Framebuffer,
}

pub fn family(device: u16) -> Option<Chip> {
    use Framebuffer::*;
    let (name, boot_id, memory) = match device {
        0x139a | 0x139b => ("GM107", 0x117, Maxwell),
        0x17c8 => ("GM200", 0x120, Maxwell),
        0x13c0 | 0x13c2 | 0x13d7 | 0x13da | 0x1617 | 0x1618 | 0x161a => ("GM204", 0x124, Maxwell),
        0x1401 | 0x1402 | 0x1436 => ("GM206", 0x126, Maxwell),
        0x1b01 | 0x1b06 => ("GP102", 0x132, Encoded),
        0x1b80 | 0x1b81 | 0x1b82 | 0x1b83 | 0x1b84 | 0x1ba0 | 0x1ba1 | 0x1ba2 | 0x1be0 | 0x1be1 => {
            ("GP104", 0x134, Encoded)
        }
        0x1c02 | 0x1c03 | 0x1c04 | 0x1c06 | 0x1c20 | 0x1c21 | 0x1c22 | 0x1c23 | 0x1c60 | 0x1c61
        | 0x1c62 => ("GP106", 0x136, Encoded),
        0x1c81 | 0x1c82 | 0x1c83 | 0x1c8c | 0x1c8d | 0x1c8f | 0x1c91 | 0x1c92 | 0x1ccc | 0x1ccd => {
            ("GP107", 0x137, Encoded)
        }
        0x1d34 => ("GP108", 0x138, Encoded),
        0x1e03 | 0x1e04 | 0x1e07 => ("TU102", 0x162, Encoded),
        0x1e81 | 0x1e82 | 0x1e84 | 0x1e87 | 0x1e89 | 0x1e90 | 0x1e91 | 0x1e93 | 0x1ec2 | 0x1ec7
        | 0x1ed0 | 0x1ed1 | 0x1ed3 => ("TU104", 0x164, Encoded),
        0x1f02 | 0x1f03 | 0x1f06 | 0x1f07 | 0x1f08 | 0x1f09 | 0x1f0a | 0x1f10 | 0x1f11 | 0x1f12
        | 0x1f14 | 0x1f15 | 0x1f42 | 0x1f47 | 0x1f50 | 0x1f51 | 0x1f54 | 0x1f55 => {
            ("TU106", 0x166, Encoded)
        }
        0x1f82 | 0x1f83 | 0x1f91 | 0x1f92 | 0x1f94 | 0x1f95 | 0x1f96 | 0x1f97 | 0x1f98 | 0x1f99
        | 0x1f9c | 0x1f9d | 0x1f9f | 0x1fa0 | 0x1fd9 | 0x1fdd => ("TU117", 0x167, Encoded),
        0x2182 | 0x2184 | 0x2187 | 0x2188 | 0x2191 | 0x2192 | 0x21c4 | 0x21d1 => {
            ("TU116", 0x168, Encoded)
        }
        0x2203 | 0x2204 | 0x2205 | 0x2206 | 0x2207 | 0x2208 | 0x220a | 0x2216 => {
            ("GA102", 0x172, Mib)
        }
        0x2414 | 0x2420 | 0x2460 => ("GA103", 0x173, Mib),
        0x2482 | 0x2484 | 0x2486 | 0x2487 | 0x2488 | 0x2489 | 0x248c | 0x248d | 0x248e | 0x249c
        | 0x249d | 0x24a0 | 0x24c7 | 0x24c8 | 0x24c9 | 0x24dc | 0x24dd | 0x24e0 => {
            ("GA104", 0x174, Mib)
        }
        0x2501 | 0x2503 | 0x2504 | 0x2507 | 0x2508 | 0x2509 | 0x2520 | 0x2521 | 0x2523 | 0x2544
        | 0x2560 | 0x2561 | 0x2563 => ("GA106", 0x176, Mib),
        0x2582 | 0x2583 | 0x2584 | 0x25a0 | 0x25a2 | 0x25a5 | 0x25a6 | 0x25a7 | 0x25a9 | 0x25aa
        | 0x25ab | 0x25ac | 0x25ad | 0x25e0 | 0x25e2 | 0x25e5 | 0x25ec | 0x25ed => {
            ("GA107", 0x177, Mib)
        }
        0x2684 | 0x2685 | 0x2689 => ("AD102", 0x192, Mib),
        0x2702 | 0x2703 | 0x2704 | 0x2705 | 0x2709 | 0x2717 | 0x2757 => ("AD103", 0x193, Mib),
        0x2782 | 0x2783 | 0x2786 | 0x2788 | 0x27a0 | 0x27b0 | 0x27b1 | 0x27b2 | 0x27b6 | 0x27b7
        | 0x27b8 | 0x27ba | 0x27bb | 0x27e0 | 0x27fa | 0x27fb => ("AD104", 0x194, Mib),
        0x2803 | 0x2805 | 0x2808 | 0x2820 | 0x2822 | 0x2860 => ("AD106", 0x196, Mib),
        0x2882 | 0x28a0 | 0x28a1 | 0x28a3 | 0x28e0 | 0x28e1 | 0x28e3 => ("AD107", 0x197, Mib),
        0x2b85 | 0x2b87 | 0x2b8c => ("GB202", 0x1b2, Mib),
        0x2c02 | 0x2c05 | 0x2c18 | 0x2c19 | 0x2c58 | 0x2c59 => ("GB203", 0x1b3, Mib),
        0x2f04 | 0x2f06 | 0x2f18 | 0x2f58 => ("GB205", 0x1b5, Mib),
        0x2d04 | 0x2d05 | 0x2d18 | 0x2d19 | 0x2d58 | 0x2d59 => ("GB206", 0x1b6, Mib),
        0x2d83 | 0x2d98 | 0x2dd8 => ("GB207", 0x1b7, Mib),
        _ => return None,
    };
    Some(Chip {
        name,
        boot_id,
        memory,
    })
}

impl Chip {
    fn size_register(self) -> Option<usize> {
        match self.memory {
            Framebuffer::Maxwell => None,
            Framebuffer::Encoded => Some(0x100ce0),
            Framebuffer::Mib => Some(0x1183a4),
        }
    }

    pub fn allows_page(self, offset: usize) -> bool {
        offset == 0
            || match self.memory {
                Framebuffer::Maxwell => {
                    matches!(offset, 0x21000 | 0x22000)
                        || (offset % 4096 == 0 && (0x110000..0x11c000).contains(&offset))
                }
                _ => self.size_register().map(|reg| reg & !4095) == Some(offset),
            }
    }

    /// Maxwell stores capacity per FBPA. GM107 exposes the total
    /// controller count. GM2xx exposes a count per memory partition
    /// plus an independent mask for whole partitions fused off.
    fn maxwell_bytes(self, read: &mut impl FnMut(usize) -> Option<u32>) -> Option<u64> {
        let partitions = read(0x22438)?;
        if !(1..=6).contains(&partitions) {
            return None;
        }
        let (controllers, disabled) = if self.boot_id == 0x117 {
            let count = read(0x2243c)?;
            if count % partitions != 0 {
                return None;
            }
            (count / partitions, 0)
        } else {
            (read(0x22458)?, read(0x21d38)?)
        };
        if !(1..=2).contains(&controllers) {
            return None;
        }
        let masked = read(0x21c14)?;
        let mut total = 0u64;
        for index in 0..partitions * controllers {
            if disabled & (1 << (index / controllers)) != 0 || masked & (1 << index) != 0 {
                continue;
            }
            let mib = read(0x11020c + index as usize * 4096)?;
            if !(1..=65536).contains(&mib) {
                return None;
            }
            total += u64::from(mib);
        }
        (256..=65536).contains(&total).then_some(total << 20)
    }

    fn decode(self, value: u32) -> Option<u64> {
        let bytes = match self.memory {
            Framebuffer::Maxwell => return None,
            Framebuffer::Encoded => {
                let units = u64::from((value >> 4) & 63);
                let bytes = units << (20 + (value & 15));
                if value & (1 << 30) != 0 {
                    bytes - bytes / 16
                } else {
                    bytes
                }
            }
            Framebuffer::Mib => u64::from(value) << 20,
        };
        (256 << 20..=65536u64 << 20)
            .contains(&bytes)
            .then_some(bytes)
    }
}

/// Identity and capacity are independent. An inaccessible capacity must
/// not default to the PCI aperture, a model name or an earlier adapter.
pub fn inspect(
    device: u16,
    mut read: impl FnMut(usize) -> Option<u32>,
) -> Option<(Chip, Option<u64>)> {
    let chip = family(device)?;
    let mut sample = |reg| {
        let word = read(reg)?;
        (word != u32::MAX && word >> 16 != 0xbadf && word == read(reg)?).then_some(word)
    };
    let boot = sample(0)?;
    if (boot >> 20) & 0x1ff != chip.boot_id {
        return None;
    }
    let size = if chip.memory == Framebuffer::Maxwell {
        chip.maxwell_bytes(&mut sample)
    } else {
        chip.size_register()
            .and_then(&mut sample)
            .and_then(|v| chip.decode(v))
    };
    (sample(0)? == boot).then_some((chip, size))
}
