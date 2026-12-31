//! What keeps the processors from resting, as `sysinfo(27)` reports it.
//! All numbers count since the start of the computer. Compare two records for
//! a rate.

use alloc::vec::Vec;

/// One interrupt source of the firmware
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirmwareSource {
    /// General event, or 256 for the power button and 257 for the sleep button
    pub number: u16,
    /// 1 method for a level, 2 method for an edge, 3 embedded controller, 4 other, 5 button
    pub kind: u8,
    pub count: u64,
}

/// The device that sends an interrupt
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    pub interrupt: usize,
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub vendor_id: u16,
    pub device_id: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cpu {
    /// It has a slow timer and may use the deeper state.
    pub resting: bool,
    /// Microseconds in HLT and in MWAIT C1 to C7
    pub idle_us: Vec<u64>,
    /// How often each interrupt ended a rest. The last entry is for others.
    pub wakes: Vec<u64>,
}

/// What the embedded controller answered when asked for its event
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    pub ms: u64,
    pub number: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wakeups {
    pub ms: u64,
    /// MWAIT number of the deeper idle state, 0 if the processor offers none
    pub deep_state: u32,
    pub firmware_interrupts: u64,
    pub unclaimed: u64,
    pub worker_rounds: u64,
    pub queries: u64,
    pub empty_answers: u64,
    pub missing_answers: u64,
    /// Thread that serves the firmware, 0 without one
    pub worker: u32,
    /// Newest first
    pub answers: Vec<Answer>,
    pub sources: Vec<FirmwareSource>,
    pub owners: Vec<Owner>,
    pub threads: Vec<Starts>,
    pub cpus: Vec<Cpu>,
}

/// A thread that ended the rest of a CPU
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Starts {
    pub tid: u32,
    /// Where it ran last
    pub cpu: u32,
    pub count: u64,
}

const STATES: usize = 8;

impl Wakeups {
    /// Read a record of version 1.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let words: Vec<u64> = bytes.chunks_exact(8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).collect();
        let (head, rest) = words.split_at_checked(8)?;
        let &[1, ms, sources, owners, threads, cpus, per_cpu, deep] = head else { return None };
        let (firmware, mut rest) = rest.split_at_checked(15)?;
        let mut pairs = |count: u64| -> Option<Vec<[u64; 2]>> {
            let (part, after) = rest.split_at_checked(usize::try_from(count).ok()?.checked_mul(2)?)?;
            rest = after;
            Some(part.chunks_exact(2).map(|p| [p[0], p[1]]).collect())
        };
        let (sources, owners, threads) = (pairs(sources)?, pairs(owners)?, pairs(threads)?);
        let per_cpu = usize::try_from(per_cpu).ok()?;
        if per_cpu <= STATES || per_cpu > 4096 || rest.len() != (per_cpu + 1).checked_mul(usize::try_from(cpus).ok()?)? {
            return None;
        }
        Some(Self {
            ms,
            deep_state: deep as u32,
            firmware_interrupts: firmware[0],
            unclaimed: firmware[1],
            worker_rounds: firmware[2],
            queries: firmware[3],
            empty_answers: firmware[4],
            missing_answers: firmware[5],
            worker: firmware[6] as u32,
            answers: firmware[7..].iter().filter(|w| **w != 0)
                .map(|w| Answer { ms: w >> 8, number: *w as u8 }).collect(),
            sources: sources.iter()
                .map(|p| FirmwareSource { number: p[0] as u16, kind: (p[0] >> 16) as u8, count: p[1] }).collect(),
            owners: owners.iter().map(|p| Owner {
                interrupt: p[0] as usize,
                bus: (p[1] >> 40) as u8,
                device: (p[1] >> 35) as u8 & 31,
                function: (p[1] >> 32) as u8 & 7,
                vendor_id: (p[1] >> 16) as u16,
                device_id: p[1] as u16,
            }).collect(),
            threads: threads.iter().map(|p| Starts { tid: p[0] as u32, cpu: (p[0] >> 32) as u32, count: p[1] }).collect(),
            cpus: rest.chunks_exact(per_cpu + 1).map(|c| Cpu {
                resting: c[0] != 0,
                idle_us: c[1..=STATES].to_vec(),
                wakes: c[STATES + 1..].to_vec(),
            }).collect(),
        })
    }

    /// Ask the kernel. `None` on other processors than x86-64 and with older
    /// kernels.
    pub fn read() -> Option<Self> {
        let mut size = crate::sys::sysinfo(27, &mut []);
        for _ in 0..4 {
            if size == u32::MAX || size > 1 << 22 {
                return None;
            }
            // More threads and sources can appear meanwhile.
            let mut bytes = alloc::vec![0; size as usize + 1024];
            size = crate::sys::sysinfo(27, &mut bytes);
            if size as usize <= bytes.len() {
                return Self::parse(&bytes[..size as usize]);
            }
        }
        None
    }

    pub fn owner(&self, interrupt: usize) -> Option<&Owner> {
        self.owners.iter().find(|o| o.interrupt == interrupt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> Vec<u64> {
        let mut words = alloc::vec![1, 90_000, 2, 1, 1, 2, 11, 0x20];
        words.extend([500, 3, 40, 30, 20, 1, 9, 80_000 << 8 | 0x26, 80_000 << 8, 0, 0, 0, 0, 0, 0]);
        words.extend([0x6e | 3 << 16, 480, 256 | 5 << 16, 1]);
        words.extend([25, 0x00a3 << 32 | 0x8086_02c8]);
        words.extend([12 | 3 << 32, 700]);
        for cpu in 0..2 {
            words.extend([cpu, 1, 2, 3, 4, 5, 6, 7, 8, 10 + cpu, 20, 30]);
        }
        words
    }
    fn bytes(words: &[u64]) -> Vec<u8> {
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    #[test]
    fn a_record_comes_back_in_parts() {
        let w = Wakeups::parse(&bytes(&record())).unwrap();
        assert_eq!((w.ms, w.deep_state, w.worker, w.empty_answers), (90_000, 0x20, 9, 20));
        assert_eq!(w.answers, [Answer { ms: 80_000, number: 0x26 }, Answer { ms: 80_000, number: 0 }]);
        assert_eq!(w.sources[1], FirmwareSource { number: 256, kind: 5, count: 1 });
        let o = w.owner(25).unwrap();
        assert_eq!((o.bus, o.device, o.function, o.vendor_id, o.device_id), (0, 0x14, 3, 0x8086, 0x02c8));
        assert_eq!(w.threads, [Starts { tid: 12, cpu: 3, count: 700 }]);
        assert!(!w.cpus[0].resting && w.cpus[1].resting);
        assert_eq!((w.cpus[1].idle_us.len(), &w.cpus[1].wakes[..]), (8, &[11, 20, 30][..]));
    }

    #[test]
    fn broken_records_are_refused() {
        let good = record();
        for cut in 0..good.len() {
            assert!(Wakeups::parse(&bytes(&good[..cut])).is_none());
        }
        for (at, value) in [(0, 2), (2, u64::MAX), (4, 1 << 62), (5, u64::MAX), (6, 0), (6, u64::MAX)] {
            let mut bad = good.clone();
            bad[at] = value;
            assert!(Wakeups::parse(&bytes(&bad)).is_none());
        }
    }
}
