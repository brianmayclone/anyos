//! Dedicated Glassy memory. The physical allocator supplies zeroed CPU
//! runs. Each RM object has a single contiguous device-domain extent.
//! Local scratch is never CPU-addressed after initialization and can use
//! many independent physical runs even on a fragmented system.
use super::{
    address::{Run, Span},
    rpc::memory::Region,
    Error, Memory, Vec, PAGE,
};

pub const STRIDE: usize = (2usize * 48 * 32 * 0x240).next_multiple_of(32768);
pub const RING: u64 = 1 << 32;
pub const WORK: u64 = 2 << 32;
pub const LOCAL: u64 = 3 << 32;
pub const DMA: u32 = 6;
pub const CHANNEL: u32 = 12;
pub const COMPUTE: u32 = 13;
pub const ENTRIES: u32 = 512;

pub struct Buffers<P: Memory> {
    _pins: Vec<P>,
    pub runs: Vec<Run>,
    pub extent: Span,
    pub regions: [Region; 5],
    pub cpu: [usize; 4],
}

impl<P: Memory> Buffers<P> {
    pub fn new(space: Span, work: usize, tpcs: u32) -> Result<Self, Error> {
        if !(1..=256).contains(&tpcs) || !(PAGE..=32 << 20).contains(&work) || work % PAGE != 0 {
            return Err(Error::Range);
        }
        let sizes = [PAGE, PAGE, PAGE, work, STRIDE * tpcs as usize];
        let bytes = sizes.iter().sum::<usize>() as u64;
        if space.start == 0
            || space.start % 4096 != 0
            || space.bytes < bytes
            || !space.start.checked_add(bytes).is_some_and(|x| x <= 1 << 47)
        {
            return Err(Error::Dma);
        }
        let mut io = space.start;
        let regions = core::array::from_fn(|i| {
            let r = Region {
                handle: 7 + i as u32,
                io,
                bytes: sizes[i] as u64,
                va: [Some(RING), None, None, Some(WORK), Some(LOCAL)][i],
                read_only: i == 0,
                notifier: i == 2,
            };
            io += r.bytes;
            r
        });
        let mut pins = Vec::new();
        let mut runs = Vec::<Run>::new();
        let count = 4 + sizes[4].div_ceil(256 * 1024);
        pins.try_reserve_exact(count).map_err(|_| Error::Memory)?;
        runs.try_reserve_exact(count).map_err(|_| Error::Memory)?;
        let mut cpu = [0; 4];
        for (i, r) in regions.iter().enumerate() {
            let mut off = 0;
            while off < sizes[i] {
                let n = if i == 4 {
                    (sizes[i] - off).min(256 * 1024)
                } else {
                    sizes[i]
                };
                let mut p = P::new(n / PAGE).ok_or(Error::Memory)?;
                let phys = p.addr();
                if phys == 0
                    || phys % 4096 != 0
                    || !phys.checked_add(n as u64).is_some_and(|x| x <= 1 << 47)
                    || p.bytes().len() != n
                {
                    return Err(Error::Dma);
                }
                let data = p.bytes_mut();
                data.fill(0);
                if i < 4 {
                    cpu[i] = data.as_mut_ptr() as usize;
                }
                runs.push(Run {
                    phys,
                    io: r.io + off as u64,
                    bytes: n,
                    writable: !r.read_only,
                });
                pins.push(p);
                off += n;
            }
        }
        // Physical overlap invalidates the plan regardless of IOVA rights.
        runs.sort_unstable_by_key(|r| r.phys);
        if runs
            .windows(2)
            .any(|p| p[0].phys + p[0].bytes as u64 > p[1].phys)
        {
            return Err(Error::Dma);
        }
        Ok(Self {
            _pins: pins,
            runs,
            extent: Span {
                start: space.start,
                bytes,
            },
            regions,
            cpu,
        })
    }
}
