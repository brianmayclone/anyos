//! ACPI 6 processor and memory affinities. Keep the firmware's potentially
//! sparse proximity domain numbers separate from compact kernel node indices.

use alloc::vec::Vec;

pub const MAX_NODES: usize = 64;

#[derive(Default)]
pub struct Topology {
    domains: Vec<u32>,
    cpus: Vec<(u32, usize)>,
    memory: Vec<(u64, u64, usize)>,
    costs: Vec<u8>,
}

fn read<const N: usize>(data: &[u8], offset: usize) -> Option<[u8; N]> {
    data.get(offset..offset + N)?.try_into().ok()
}

fn valid_sdt(data: &[u8], sig: &[u8; 4]) -> bool {
    data.get(..4) == Some(sig)
        && read(data, 4).map(u32::from_le_bytes) == Some(data.len() as u32)
        && data.iter().fold(0u8, |acc, &b| acc.wrapping_add(b)) == 0
}

impl Topology {
    fn node(&mut self, domain: u32) -> Option<usize> {
        if let Some(idx) = self.domains.iter().position(|&id| id == domain) {
            return Some(idx);
        }
        let idx = self.domains.len();
        if idx == MAX_NODES {
            return None;
        }
        self.domains.push(domain);
        Some(idx)
    }

    fn add_cpu(&mut self, domain: u32, apic: u32) -> Option<()> {
        let node = self.node(domain)?;
        if let Some(idx) = self.cpu_node(apic) {
            return (idx == node).then_some(());
        }
        self.cpus.push((apic, node));
        Some(())
    }

    /// Reject ambiguous tables as a unit. The caller retains the UMA policy.
    pub fn from_srat(data: &[u8]) -> Option<Self> {
        if !valid_sdt(data, b"SRAT") {
            return None;
        }
        let mut rest = data.get(48..)?;
        let mut result = Self::default();
        while !rest.is_empty() {
            let len = *rest.get(1)? as usize;
            if len < 2 {
                return None;
            }
            let e = rest.get(..len)?;
            rest = &rest[len..];
            let u32_at = |offset| read(e, offset).map(u32::from_le_bytes);
            match e[0] {
                0 if len < 16 => return None,
                0 if u32_at(4)? & 1 != 0 => {
                    let domain = if data[8] < 2 {
                        e[2] as u32
                    } else {
                        u32::from_le_bytes([e[2], e[9], e[10], e[11]])
                    };
                    result.add_cpu(domain, e[3] as u32)?;
                }
                1 if len < 40 => return None,
                1 if u32_at(28)? & 1 != 0 => {
                    let base = u64::from_le_bytes(read(e, 8)?);
                    let size = u64::from_le_bytes(read(e, 16)?);
                    if size == 0 {
                        continue;
                    }
                    let node = result.node(u32_at(2)?)?;
                    result.memory.push((base, base.checked_add(size)?, node));
                }
                2 if len < 24 => return None,
                2 if u32_at(12)? & 1 != 0 => result.add_cpu(u32_at(4)?, u32_at(8)?)?,
                _ => {}
            }
        }
        result.memory.sort_unstable_by_key(|r| r.0);
        if result.memory.windows(2).any(|p| p[0].1 > p[1].0)
            || result.memory.is_empty()
            || result.cpus.is_empty()
        {
            return None;
        }
        Some(result)
    }

    pub fn set_slit(&mut self, data: &[u8]) -> Option<()> {
        if !valid_sdt(data, b"SLIT") {
            return None;
        }
        let n = usize::try_from(u64::from_le_bytes(read(data, 36)?)).ok()?;
        let matrix = data.get(44..)?;
        if n.checked_mul(n)? != matrix.len() || self.domains.iter().any(|&d| d as usize >= n) {
            return None;
        }
        let mut costs = Vec::with_capacity(self.count() * self.count());
        for &a in &self.domains {
            for &b in &self.domains {
                let value = matrix[a as usize * n + b as usize];
                if (a == b && value != 10) || (a != b && value <= 10) {
                    return None;
                }
                costs.push(value);
            }
        }
        self.costs = costs;
        Some(())
    }

    pub fn count(&self) -> usize {
        self.domains.len()
    }
    pub fn cpu_node(&self, apic: u32) -> Option<usize> {
        self.cpus.iter().find(|p| p.0 == apic).map(|p| p.1)
    }
    pub fn memory_node(&self, phys: u64) -> Option<usize> {
        let i = self.memory.partition_point(|r| r.1 <= phys);
        self.memory.get(i).filter(|r| r.0 <= phys).map(|r| r.2)
    }
    pub fn section_node(&self, start: u64, end: u64) -> Option<usize> {
        let mut nodes = self
            .memory
            .iter()
            .filter(|r| r.0 < end && start < r.1)
            .map(|r| r.2);
        let first = nodes.next()?;
        nodes.all(|n| n == first).then_some(first)
    }
    pub fn distance(&self, src: usize, dst: usize) -> u8 {
        if src == dst {
            return 10;
        }
        if src >= self.count() || dst >= self.count() {
            return 20;
        }
        self.costs
            .get(src * self.count() + dst)
            .copied()
            .unwrap_or(20)
    }
}
