//! Describes the machine to a guest with UEFI: maker, processors and memory.
//! SeaBIOS writes such tables itself. Format: SMBIOS 3.0 of the DMTF.
use super::layout::Layout;
use alloc::{string::String, vec::Vec};

const MAKER: &str = "anyOS";
const PRODUCT: &str = "Anywhere Virtual Machine";
const NO_HANDLE: u16 = 0xffff;
const MEMORY: u16 = 0x1000;

/// One structure. Texts follow it and are counted from one.
struct Table {
    bytes: Vec<u8>,
    texts: Vec<u8>,
    count: u8,
}

impl Table {
    fn new(kind: u8, handle: u16) -> Self {
        let handle = handle.to_le_bytes();
        Self { bytes: alloc::vec![kind, 0, handle[0], handle[1]], texts: Vec::new(), count: 0 }
    }

    fn put(mut self, bytes: &[u8]) -> Self {
        self.bytes.extend_from_slice(bytes);
        self
    }

    fn word(self, value: u16) -> Self {
        self.put(&value.to_le_bytes())
    }

    fn text(mut self, text: &str) -> Self {
        if text.is_empty() {
            return self.put(&[0]);
        }
        self.texts.extend(text.bytes().filter(|b| *b != 0));
        self.texts.push(0);
        self.count += 1;
        let number = self.count;
        self.put(&[number])
    }

    fn end(mut self, out: &mut Vec<u8>) {
        self.bytes[1] = self.bytes.len() as u8;
        out.append(&mut self.bytes);
        out.append(&mut self.texts);
        if self.count == 0 {
            out.push(0);
        }
        out.push(0);
    }
}

/// The name that the processor gives itself.
fn processor() -> String {
    use core::arch::x86_64::__cpuid;
    #[allow(unused_unsafe)]
    let name: Vec<u8> = unsafe {
        if __cpuid(0x8000_0000).eax < 0x8000_0004 {
            return String::new();
        }
        (0x8000_0002..=0x8000_0004)
            .map(|leaf| __cpuid(leaf))
            .flat_map(|r| [r.eax, r.ebx, r.ecx, r.edx])
            .flat_map(u32::to_le_bytes)
            .take_while(|b| *b != 0)
            .collect()
    };
    String::from(String::from_utf8_lossy(&name).trim())
}

fn tables(cpus: u32, layout: Layout, processor: &str) -> Vec<u8> {
    let mut out = Vec::new();
    // No serial number and no identifier, a guest could be recognized by them.
    let system = Table::new(1, 0x100).text(MAKER).text(PRODUCT).put(&[0; 18]);
    system.put(&[6, 0, 0]).end(&mut out);
    let case = Table::new(3, 0x300).text(MAKER).put(&[1, 0, 0, 0, 3, 3, 3, 2]);
    case.put(&[0; 9]).end(&mut out);

    let cores = cpus.min(255) as u8;
    let chip = Table::new(4, 0x400).text("CPU 0").put(&[3, 2, 0]).put(&[0; 8]).text(processor);
    // Unknown voltage and speed, in use, fits in no known socket.
    let chip = chip.put(&[0; 7]).put(&[0x41, 1]);
    let chip = chip.word(NO_HANDLE).word(NO_HANDLE).word(NO_HANDLE).put(&[0; 3]);
    // 64 bits and several cores.
    let chip = chip.put(&[cores; 3]).word(if cpus > 1 { 0xc } else { 4 }).word(2);
    chip.word(cpus as u16).word(cpus as u16).word(cpus as u16).end(&mut out);

    let mib = layout.low_mib + layout.high_mib;
    let array = Table::new(16, MEMORY).put(&[3, 3, 3]).put(&(mib << 10).to_le_bytes());
    array.word(0xfffe).word(1).put(&[0; 8]).end(&mut out);
    let (size, large) = if mib < 0x7fff { (mib as u16, 0) } else { (0x7fff, mib) };
    let module = Table::new(17, 0x1100).word(MEMORY).word(0xfffe).word(64).word(64).word(size);
    let module = module.put(&[9, 0]).text("DIMM 0").put(&[0, 7]).word(2).word(0).text(MAKER);
    module.put(&[0; 4]).put(&large.to_le_bytes()).put(&[0; 8]).end(&mut out);
    let low = (0, u64::from(layout.low_mib));
    let high = (4096, 4096 + u64::from(layout.high_mib));
    for (i, (start, end)) in [low, high].into_iter().filter(|(a, b)| a < b).enumerate() {
        let part = Table::new(19, 0x1300 + i as u16);
        let part = part.put(&((start << 10) as u32).to_le_bytes());
        let part = part.put(&(((end << 10) - 1) as u32).to_le_bytes());
        part.word(MEMORY).put(&[1]).put(&[0; 16]).end(&mut out);
    }
    Table::new(32, 0x2000).put(&[0; 7]).end(&mut out);
    Table::new(127, 0x7f00).end(&mut out);
    out
}

/// The files with the tables and their description for the firmware.
pub(super) fn files(cpus: u32, layout: Layout) -> [(&'static str, Vec<u8>); 2] {
    let tables = tables(cpus, layout, &processor());
    let mut anchor = b"_SM3_\0\x18\x03\0\0\x01\0".to_vec();
    anchor.extend_from_slice(&(tables.len() as u32).to_le_bytes());
    anchor.extend_from_slice(&[0; 8]); // The firmware puts the address here.
    anchor[5] = anchor.iter().fold(0u8, |sum, b| sum.wrapping_sub(*b));
    [("etc/smbios/smbios-anchor", anchor), ("etc/smbios/smbios-tables", tables)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_table_has_the_length_of_the_standard() {
        for memory in [512, 3072, 6144, 32768] {
            let tables = tables(4, Layout::new(memory), "Some CPU");
            let (mut at, mut seen, mut mapped) = (0, Vec::new(), 0u64);
            while at < tables.len() {
                let (kind, length) = (tables[at], tables[at + 1] as usize);
                seen.push((kind, length));
                if kind == 19 {
                    let word = |i| u32::from_le_bytes(tables[at + i..at + i + 4].try_into().unwrap());
                    mapped += u64::from(word(8) - word(4)) + 1;
                }
                at += length;
                at += tables[at..].windows(2).position(|w| w == [0, 0]).unwrap() + 2;
            }
            seen.dedup();
            let expected = [(1, 27), (3, 22), (4, 48), (16, 23), (17, 40), (19, 31), (32, 11), (127, 4)];
            assert_eq!(seen, expected);
            assert_eq!(mapped, u64::from(memory) << 10);
        }
    }

    #[test]
    fn the_description_fits_the_tables() {
        let [(_, anchor), (_, tables)] = files(2, Layout::new(2048));
        assert_eq!(anchor.len(), 24);
        assert_eq!(anchor.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)), 0);
        assert_eq!(anchor[12..16], (tables.len() as u32).to_le_bytes());
        if let Ok(path) = std::env::var("AVM_SMBIOS") {
            let mut dump = anchor;
            dump[16] = 32;
            dump[5] = dump[5].wrapping_sub(32);
            dump.resize(32, 0);
            dump.extend(tables);
            std::fs::write(path, dump).unwrap();
        }
    }
}
