//! Read-only IP discovery for a single logical die. The legacy VCN path
//! keeps the stricter Granite Ridge layout. Input must be a stable copy.
//! Never derive an MMIO pointer or a PCI aperture from a discovery table.

/// Default discovery location relative to the end of actual VRAM.
/// A separately advertised PSP/ACPI location may supersede this.
pub const TMR_OFFSET: usize = 64 * 1024;
pub const TMR_BYTES: usize = 10 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Startup {
    Ready,
    Pending,
    Timeout,
    Inaccessible,
}

/// MP0 C2PMSG_33 bit 31 is set when firmware has populated the discovery
/// table. Explicit boots may encounter a GPU just powered on. Space reads
/// one millisecond apart, with both a wall-clock and a stalled-clock bound.
/// Passive probes use a zero rate and perform one read without waiting.
pub fn readiness(
    mut read: impl FnMut() -> u32,
    mut clock: impl FnMut() -> u64,
    hz: u64,
) -> Startup {
    let first = read();
    if first == u32::MAX {
        return Startup::Inaccessible;
    }
    if first >> 31 != 0 {
        return Startup::Ready;
    }
    if !(1_000_000..=100_000_000_000).contains(&hz) {
        return Startup::Pending;
    }
    let start = clock();
    let mut previous = 0;
    for _ in 0..1000 {
        let deadline = previous + hz.div_ceil(1000);
        let mut elapsed = 0;
        for _ in 0..250_000 {
            elapsed = clock().wrapping_sub(start);
            if elapsed >= deadline {
                break;
            }
            core::hint::spin_loop();
        }
        if elapsed < deadline || elapsed > hz {
            return Startup::Timeout;
        }
        previous = elapsed;
        let msg = read();
        if msg == u32::MAX {
            return Startup::Inaccessible;
        }
        if msg >> 31 != 0 {
            return Startup::Ready;
        }
    }
    Startup::Timeout
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vcn {
    pub ip: (u8, u8, u8),
    /// SOC15 segment bases in dwords. Not physical addresses.
    pub base_dw: [u32; 3],
    pub decode_disabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Bounds,
    Signature,
    Version,
    Checksum,
    Topology,
    Harvest,
    EncodeDisabled,
    CodecDisabled,
}

fn half(data: &[u8], at: usize) -> Result<usize, Error> {
    let d = data.get(at..at + 2).ok_or(Error::Bounds)?;
    Ok(u16::from_le_bytes([d[0], d[1]]) as usize)
}
fn word(data: &[u8], at: usize) -> Result<u32, Error> {
    let d = data.get(at..at + 4).ok_or(Error::Bounds)?;
    Ok(u32::from_le_bytes(d.try_into().unwrap()))
}
fn check(data: &[u8], expected: usize) -> Result<(), Error> {
    let sum = data.iter().fold(0u16, |a, &v| a.wrapping_add(u16::from(v)));
    if sum as usize != expected {
        return Err(Error::Checksum);
    }
    Ok(())
}

pub fn parse(input: &[u8]) -> Result<Vcn, Error> {
    scan(input, false, false)
}

/// In addition to the video IP, require the exact MMIO layout of the
/// memory hubs, PSP and SMU before considering programming an engine.
pub fn granite_ridge(input: &[u8]) -> Result<Vcn, Error> {
    scan(input, true, false)
}

/// The graphics autoload set additionally contains SDMA 5.2.6.
pub fn granite_compute(input: &[u8]) -> Result<Vcn, Error> {
    scan(input, true, true)
}

fn table(
    data: &[u8],
    dir: usize,
    count: usize,
    id: usize,
    signature: u32,
    fixed: usize,
) -> Result<(usize, &[u8]), Error> {
    let min = dir + count * 8;
    let row = dir + id * 8;
    let off = half(data, row)?;
    let len = half(data, row + 4)?;
    if off < min || (fixed != 0 && len != fixed) {
        return Err(Error::Bounds);
    }
    let t = data.get(off..off + len).ok_or(Error::Bounds)?;
    if word(t, 0)? != signature {
        return Err(Error::Signature);
    }
    check(t, half(data, row + 2)?)?;
    Ok((off, t))
}

fn overlaps(a: usize, n: usize, b: usize, m: usize) -> bool {
    a < b + m && b < a + n
}

struct Records<'a> {
    data: &'a [u8],
    dir: usize,
    count: usize,
    ips: &'a [u8],
    disabled: &'a [u8],
    start: usize,
    harv: usize,
    ver: usize,
    stride: usize,
    entries: usize,
    at: usize,
}

fn records(input: &[u8]) -> Result<Records<'_>, Error> {
    if word(input, 0)? != 0x28211407 {
        return Err(Error::Signature);
    }
    let n = half(input, 10)?;
    let data = input.get(..n).ok_or(Error::Bounds)?;
    check(data.get(10..).ok_or(Error::Bounds)?, half(input, 8)?)?;
    // Only the first four entries are used here. Version 2 has a
    // variable-sized directory. Earlier versions have fixed slots.
    let (dir, count) = match half(data, 4)? {
        0 | 1 => (12, 4),
        2 => (16, half(data, 12)?),
        _ => return Err(Error::Version),
    };
    let min = dir + count * 8;
    if count < 4 || min > n {
        return Err(Error::Bounds);
    }
    let (start, ips) = table(data, dir, count, 0, 0x53445049, 0)?;
    let (harv, disabled) = table(data, dir, count, 2, 0x56524148, 136)?;
    if overlaps(start, ips.len(), harv, disabled.len())
        || ips.len() < 80
        || half(ips, 6)? != ips.len()
    {
        return Err(Error::Bounds);
    }
    if half(ips, 12)? != 1 || half(ips, 14)? != 0 {
        return Err(Error::Topology);
    }
    let ver = half(ips, 4)?;
    let stride = match ver {
        1..=3 => 4,
        4 if ips[78] & 1 != 0 => 8,
        4 => 4,
        _ => return Err(Error::Version),
    };
    // Die offsets are relative to the start of the entire binary.
    let pos = half(ips, 16)?.checked_sub(start).ok_or(Error::Bounds)?;
    if pos < 80 || half(ips, pos)? != 0 {
        return Err(Error::Topology);
    }
    let entries = half(ips, pos + 2)?;
    let at = pos + 4;
    Ok(Records {
        data,
        dir,
        count,
        ips,
        disabled,
        start,
        harv,
        ver,
        stride,
        entries,
        at,
    })
}

type Ip = (u8, u8, u8);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Graphics {
    pub gc: Ip,
    pub mp0: Ip,
    pub mmhub: Ip,
    pub gc_base_dw: [u32; 2],
}

/// Inventory only. These offsets are diagnostic data, never MMIO authority.
/// A missing or fused GC, MP0 or memory hub precludes private queue setup.
/// A missing VCN (or a fused encoder) does not preclude graphics work.
pub fn graphics(input: &[u8]) -> Result<Graphics, Error> {
    let Records {
        ips,
        disabled,
        ver,
        stride,
        entries,
        mut at,
        ..
    } = records(input)?;
    if word(disabled, 4)? != 1 {
        return Err(Error::Version);
    }
    let mut versions = [None; 3];
    let mut gc_base_dw = [0; 2];
    let index = |id| match id {
        11 => Some(0),
        255 => Some(1),
        34 => Some(2),
        _ => None,
    };
    for _ in 0..entries {
        let d = ips.get(at..at + 8).ok_or(Error::Bounds)?;
        let end = at + 8 + usize::from(d[3]) * stride;
        let regs = ips.get(at + 8..end).ok_or(Error::Bounds)?;
        at = end;
        let hw = half(d, 0)?;
        if hw == 0 || hw == 0xffff {
            return Err(Error::Topology);
        }
        let Some(i) = index(hw) else {
            continue;
        };
        if d[2] != 0 || versions[i].is_some() || d[3] == 0 || d[4] == 0 || d[4] == 255 {
            return Err(Error::Topology);
        }
        if ver <= 2 && d[7] & 15 != 0 {
            return Err(Error::Harvest);
        }
        versions[i] = Some((d[4], d[5], d[6]));
        if i == 0 {
            for (j, base) in gc_base_dw.iter_mut().enumerate() {
                let raw = word(regs, j * stride)?;
                *base = if stride == 8 { raw & 0x3fff_ffff } else { raw };
                if *base == 0 || *base >= 1 << 30 {
                    return Err(Error::Bounds);
                }
            }
            if gc_base_dw[0] == gc_base_dw[1] {
                return Err(Error::Topology);
            }
        }
    }
    for slot in disabled[8..].chunks_exact(4) {
        if index(half(slot, 0)?).is_some() && slot[2] == 0 {
            return Err(Error::Harvest);
        }
    }
    let [Some(gc), Some(mp0), Some(mmhub)] = versions else {
        return Err(Error::Topology);
    };
    Ok(Graphics {
        gc,
        mp0,
        mmhub,
        gc_base_dw,
    })
}

fn scan(input: &[u8], full: bool, compute: bool) -> Result<Vcn, Error> {
    let Records {
        data,
        dir,
        count,
        ips,
        disabled,
        start,
        harv,
        ver,
        stride,
        entries,
        mut at,
    } = records(input)?;
    let mut found = None;
    let mut blocks = 0u8;
    for _ in 0..entries {
        let d = ips.get(at..at + 8).ok_or(Error::Bounds)?;
        let end = at + 8 + usize::from(d[3]) * stride;
        let regs = ips.get(at + 8..end).ok_or(Error::Bounds)?;
        at = end;
        let hw = half(d, 0)?;
        if hw != 12 {
            if full {
                let (bit, version, segment, base) = match hw {
                    255 => (1, [13, 0, 5], 0, 0x16000),          // MP0
                    42 if compute => (32, [5, 2, 6], 0, 0x1260), // SDMA0
                    11 => (2, [10, 3, 6], 0, 0x1260),            // GC
                    34 => (4, [2, 4, 1], 1, 0x1a000),            // MMHUB
                    108 => (8, [7, 3, 0], 2, 0xd20),             // NBIF
                    1 => (16, [13, 0, 5], 0, 0x16000),           // MP1
                    _ => continue,
                };
                let base_dw = |slot: usize| -> Result<u32, Error> {
                    let value = word(regs, stride * slot)?;
                    Ok(if stride == 8 {
                        value & 0x3fffffff
                    } else {
                        value
                    })
                };
                if blocks & bit != 0
                    || d[2] != 0
                    || d[4..7] != version
                    || (ver <= 2 && d[7] & 15 != 0)
                    // PCIE_INDEX2 and DATA2 use NBIF segment 0.
                    || (hw == 108 && base_dw(0)? != 0)
                    // RLC_RLCS_BOOTLOAD_STATUS is in GC segment 1.
                    || (compute && hw == 11 && base_dw(1)? != 0xa000)
                    || base_dw(segment)? != base
                {
                    return Err(Error::Topology);
                }
                blocks |= bit;
            }
            continue;
        }
        if found.is_some() || d[2] != 0 || d[3] != 3 {
            return Err(Error::Topology);
        }
        let ip = (d[4], d[5], d[6] & 0x3f);
        if ip != (3, 1, 2) {
            return Err(Error::Version);
        }
        if d[6] & 0x80 != 0 {
            return Err(Error::EncodeDisabled);
        }
        // Since v3 the low nibble is a subrevision, not a fuse.
        if ver <= 2 && d[7] & 15 != 0 {
            return Err(Error::Harvest);
        }
        let mut base_dw = [0; 3];
        for (i, dst) in base_dw.iter_mut().enumerate() {
            let v = word(regs, i * stride)?;
            *dst = if stride == 8 { v & 0x3fffffff } else { v };
            if *dst == 0 || *dst >= 1 << 30 {
                return Err(Error::Bounds);
            }
        }
        found = Some(Vcn {
            ip,
            base_dw,
            decode_disabled: d[6] & 0x40 != 0,
        });
    }
    let vcn = found.ok_or(Error::Topology)?;
    if full {
        if blocks != (if compute { 63 } else { 31 }) || vcn.base_dw != [0x7800, 0x7e00, 0x2403000] {
            return Err(Error::Topology);
        }
        // This generation uses ATOM reservations. Decline newer layouts
        // advertising additional memory regions until all are accounted for.
        if (count >= 7 || (dir == 12 && start >= 68)) && half(data, dir + 6 * 8)? != 0 {
            return Err(Error::Version);
        }
    }
    // HARV has 32 four-byte entries. Check all of them, including any
    // stale entries after an empty slot, before allowing the encoder.
    for slot in disabled[8..].chunks_exact(4) {
        if (half(slot, 0)? == 12
            || (compute && half(slot, 0)? == 42)
            || (full && matches!(half(slot, 0)?, 1 | 11 | 34 | 108 | 255)))
            && slot[2] == 0
        {
            return Err(Error::Harvest);
        }
    }
    // Optional VCN info v1 has an additional codec-specific fuse mask.
    if half(data, dir + 24)? != 0 || half(data, dir + 28)? != 0 {
        let (off, info) = table(data, dir, count, 3, 0x004e4356, 96)?;
        if overlaps(off, info.len(), start, ips.len())
            || overlaps(off, info.len(), harv, disabled.len())
        {
            return Err(Error::Bounds);
        }
        if half(info, 4)? != 1 || word(info, 8)? != 96 {
            return Err(Error::Version);
        }
        if word(info, 12)? != 1 || word(info, 16)? != 0 {
            return Err(Error::Topology);
        }
        if word(info, 20)? & 8 != 0 {
            return Err(Error::CodecDisabled);
        }
    }
    Ok(vcn)
}
