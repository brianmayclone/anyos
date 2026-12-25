//! Who has asked for memory, as `extension-host/memory.c` has counted it.
use alloc::{collections::BTreeMap, string::String, vec::Vec};

use super::profile::{Place, Places};

const MAGIC: &[u8] = b"anyOSmemory 1\n\0";
/// The head and every entry have the same size.
const ENTRY: usize = 256;
const FRAMES: usize = 26;

/// All blocks that were asked for on the same way through the program.
struct Way {
    blocks: u64,
    bytes: u64,
    left_blocks: u64,
    left_bytes: u64,
    /// From the inside to the outside.
    stack: Vec<u64>,
}

pub struct MemoryUse {
    ways: Vec<Way>,
    /// Bytes not freed at the end, and the most at once.
    pub left: u64,
    pub most: u64,
    /// Blocks whose way is not known.
    pub other: u64,
}

/// A line of the program that asks for memory.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Site {
    pub function: String,
    pub file: String,
    pub line: u32,
    /// Who has called the function.
    pub caller: String,
    /// The line is in the source text of the user.
    pub own: bool,
    pub blocks: u64,
    pub bytes: u64,
    pub left_blocks: u64,
    pub left_bytes: u64,
}

fn number(data: &[u8], index: usize) -> u64 {
    data.get(index * 8..index * 8 + 8).and_then(|b| b.try_into().ok()).map_or(0, u64::from_le_bytes)
}

/// The used part of the file, `None` if nothing was counted.
pub fn compact(file: &[u8]) -> Option<Vec<u8>> {
    let mut entries = file.chunks_exact(ENTRY);
    let mut out = entries.next().filter(|head| head.starts_with(MAGIC))?.to_vec();
    entries.filter(|e| number(e, 1) > 0).for_each(|e| out.extend_from_slice(e));
    (out.len() > ENTRY).then_some(out)
}

impl MemoryUse {
    pub fn parse(data: &[u8]) -> Option<Self> {
        let mut entries = data.chunks_exact(ENTRY);
        let head = entries.next().filter(|head| head.starts_with(MAGIC))?;
        let ways = entries.map(|e| Way {
            blocks: number(e, 1),
            bytes: number(e, 2),
            left_blocks: number(e, 3),
            left_bytes: number(e, 4),
            // Calls return behind themselves. The call itself is meant.
            stack: (0..(number(e, 5) as usize).min(FRAMES)).map(|i| number(e, 6 + i).saturating_sub(1)).collect(),
        });
        Some(Self { ways: ways.collect(), left: number(head, 2), most: number(head, 3), other: number(head, 4) })
    }

    pub fn addresses(&self) -> impl Iterator<Item = u64> + '_ {
        self.ways.iter().flat_map(|w| w.stack.iter().copied())
    }

    pub fn bytes(&self) -> u64 {
        self.ways.iter().map(|w| w.bytes).sum()
    }

    /// The places that ask for memory. What was not freed comes first.
    pub fn sites(&self, places: &Places) -> Vec<Site> {
        let mut found: BTreeMap<(&str, u32, &str, &str), Site> = BTreeMap::new();
        for way in &self.ways {
            let all = || way.stack.iter().filter_map(|a| places.get(a)).flatten();
            // Libraries only pass on what the program wants.
            let mut own = all().filter(|p| is_own(p));
            let first = own.next();
            let Some(place) = first.or_else(|| all().next()) else { continue };
            let caller = own.find(|p| p.function != place.function).map_or("", |p| p.function.as_str());
            let site = found.entry((&place.file, place.line, &place.function, caller)).or_default();
            site.own = first.is_some();
            site.blocks += way.blocks;
            site.bytes += way.bytes;
            site.left_blocks += way.left_blocks;
            site.left_bytes += way.left_bytes;
        }
        let mut out: Vec<Site> = found
            .into_iter()
            .map(|((file, line, function, caller), site)| Site { function: function.into(), file: file.into(), line, caller: caller.into(), ..site })
            .collect();
        out.sort_by(|a, b| (b.left_bytes, b.bytes).cmp(&(a.left_bytes, a.bytes)));
        out
    }
}

/// A name for a narrow column. Its end tells more than its beginning.
pub fn narrow(name: &str) -> &str {
    const ROOM: usize = 15;
    let mut rest = name;
    while rest.len() > ROOM && !rest.contains('<') {
        match rest.split_once("::") {
            // A nameless function needs the one around it.
            Some((_, tail)) if !tail.starts_with('{') => rest = tail,
            _ => break,
        }
    }
    rest
}

/// Whether the source text belongs to the user, not to a library.
fn is_own(place: &Place) -> bool {
    const FOREIGN: &[&str] = &["/usr/", "/build/", "/rustc/", "/rust/", "/opt/", "/lib/"];
    place.line > 0
        && place.file.starts_with('/')
        && !FOREIGN.iter().any(|f| place.file.starts_with(f))
        && !place.file.contains("/.cargo/")
        && !place.file.contains("/../sysdeps/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn entry(numbers: &[u64]) -> Vec<u8> {
        let mut out: Vec<u8> = numbers.iter().flat_map(|n| n.to_le_bytes()).collect();
        out.resize(ENTRY, 0);
        out
    }

    #[test]
    fn memory_is_shown_where_the_program_asks() {
        let mut file = entry(&[0, 0, 170, 900, 1]);
        file[..MAGIC.len()].copy_from_slice(MAGIC);
        file.extend(entry(&[]));
        file.extend(entry(&[7, 2, 200, 1, 100, 3, 0x11, 0x21, 0x31]));
        file.extend(entry(&[9, 5, 50, 0, 0, 2, 0x21, 0x31]));
        file.extend(entry(&[3, 1, 70, 1, 70, 1, 0x91]));
        let data = compact(&file).unwrap();
        assert_eq!(data.len(), 4 * ENTRY);
        let memory = MemoryUse::parse(&data).unwrap();
        assert_eq!((memory.left, memory.most, memory.other, memory.bytes()), (170, 900, 1, 320));
        assert_eq!(memory.addresses().collect::<Vec<_>>(), [0x10, 0x20, 0x30, 0x20, 0x30, 0x90]);

        let place = |function: &str, file: &str, line| Place { function: function.into(), file: file.into(), line };
        let places = Places::from([
            (0x10, vec![place("operator new", "/usr/include/new", 5)]),
            (0x20, vec![place("grow", "/home/me/a.c", 7)]),
            (0x30, vec![place("main", "/home/me/a.c", 20)]),
            (0x90, vec![place("do_alloc", "/rust/deps/hashbrown/src/raw/alloc.rs", 18)]),
        ]);
        let sites = memory.sites(&places);
        // Both ways lead through the same line.
        assert_eq!(sites.len(), 2);
        let grow = &sites[0];
        assert_eq!((grow.function.as_str(), grow.caller.as_str(), grow.line, grow.own), ("grow", "main", 7, true));
        assert_eq!((grow.blocks, grow.bytes, grow.left_blocks, grow.left_bytes), (7, 250, 1, 100));
        assert_eq!((sites[1].function.as_str(), sites[1].own), ("do_alloc", false));

        assert_eq!(narrow("myprogram2::forget"), "forget");
        assert_eq!(narrow("myprogram2::squares::{closure#0}"), "squares::{closure#0}");
        assert_eq!((narrow("app::main"), narrow("myprogram2::main"), narrow("a_long_function_name")), ("app::main", "main", "a_long_function_name"));

        assert!(compact(&file[..ENTRY * 2]).is_none() && compact(b"").is_none());
        assert!(MemoryUse::parse(&[0; ENTRY]).is_none());
    }
}
