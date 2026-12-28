//! Records of programs from other systems: `lxegui` keeps those of Linux
//! programs, `mxe` those of macOS programs. Every program has a folder of its
//! own, in which the names of the records are numbers.
use alloc::{format, string::String, vec::Vec};

/// The keyring takes no larger secret.
pub const MAX_RECORD: usize = 16 * 1024;

#[derive(Debug)]
pub struct Failed;

pub trait Records {
    /// The names that begin like this, without that beginning.
    fn names(&mut self, prefix: &str) -> Result<Vec<String>, Failed>;
    /// Any number for a new record.
    fn number(&mut self) -> u32;
    /// `None` when there is no such record.
    fn load(&mut self, name: &str) -> Result<Option<Vec<u8>>, Failed>;
    fn store(&mut self, name: &str, data: &[u8]) -> Result<(), Failed>;
    fn delete(&mut self, name: &str) -> Result<(), Failed>;
}

/// A name that is valid in the keyring and differs for every program path.
pub fn folder(system: &str, program: &str) -> String {
    let hash = program.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    let name: String = program.rsplit('/').next().unwrap_or("").chars().take(40)
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    format!("{system}/{name}-{hash:016x}")
}

/// The numbers of all records.
fn numbers(folder: &str, records: &mut impl Records) -> Result<Vec<u32>, Failed> {
    let mut all: Vec<u32> = records.names(&format!("{folder}/"))?.iter().filter_map(|name| name.parse().ok()).collect();
    all.sort_unstable();
    Ok(all)
}

pub const LIST: u8 = 0;
pub const LOAD: u8 = 1;
/// Number 0 makes a new record.
pub const STORE: u8 = 2;
pub const DELETE: u8 = 3;

/// The value and the data of a successful answer. Each one changes one record
/// at most, so nothing is left half done. Who does not get an answer to STORE
/// or DELETE has to ask for the list: the keyring may have done it anyway.
pub fn run(what: u8, number: u32, data: &[u8], folder: &str, records: &mut impl Records) -> Result<(u32, Vec<u8>), Failed> {
    let name = |number| format!("{folder}/{number}");
    match what {
        LIST => Ok((0, numbers(folder, records)?.iter().flat_map(|n| n.to_le_bytes()).collect())),
        // Another instance of the program may have removed it since the list: number 0.
        LOAD => Ok(records.load(&name(number))?.map_or((0, Vec::new()), |data| (number, data))),
        STORE if data.len() <= MAX_RECORD => {
            let known = numbers(folder, records)?;
            let number = match number {
                // Two instances may make one at the same time.
                0 => (0..100).map(|_| records.number()).find(|n| *n != 0 && !known.contains(n)).ok_or(Failed)?,
                n if known.contains(&n) => n,
                _ => return Err(Failed),
            };
            records.store(&name(number), data)?;
            Ok((number, Vec::new()))
        }
        DELETE => records.delete(&name(number)).map(|()| (number, Vec::new())),
        _ => Err(Failed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{collections::BTreeMap, vec};

    /// With numbers that repeat, and a disk that may refuse.
    #[derive(Default)]
    struct Memory { all: BTreeMap<String, Vec<u8>>, calls: u32, broken: bool }
    impl Memory {
        fn works(&self) -> Result<(), Failed> { if self.broken { Err(Failed) } else { Ok(()) } }
    }
    impl Records for Memory {
        fn names(&mut self, prefix: &str) -> Result<Vec<String>, Failed> {
            self.works().map(|()| self.all.keys().filter_map(|k| k.strip_prefix(prefix)).map(String::from).collect())
        }
        fn number(&mut self) -> u32 { self.calls += 1; self.calls / 3 }
        fn load(&mut self, name: &str) -> Result<Option<Vec<u8>>, Failed> { self.works().map(|()| self.all.get(name).cloned()) }
        fn store(&mut self, name: &str, data: &[u8]) -> Result<(), Failed> { self.works().map(|()| drop(self.all.insert(name.into(), data.into()))) }
        fn delete(&mut self, name: &str) -> Result<(), Failed> { self.works().map(|()| drop(self.all.remove(name))) }
    }

    #[test]
    fn programs_have_records_of_their_own() {
        let (mut all, a, b) = (Memory::default(), folder("mxe", "/Applications/A.app"), folder("mxe", "/Applications/B.app"));
        assert_eq!(run(STORE, 0, b"one", &a, &mut all).unwrap().0, 1);
        assert_eq!(run(STORE, 0, b"two", &a, &mut all).unwrap().0, 2);
        assert_eq!(run(LIST, 0, b"", &b, &mut all).unwrap().1, b"");
        assert_eq!(run(LOAD, 1, b"", &b, &mut all).unwrap(), (0, vec![]));
        run(STORE, 1, b"new", &a, &mut all).unwrap();
        assert_eq!(run(LOAD, 1, b"", &a, &mut all).unwrap(), (1, b"new".to_vec()));
        run(DELETE, 1, b"", &a, &mut all).unwrap();
        assert_eq!(run(LOAD, 1, b"", &a, &mut all).unwrap().0, 0);
        assert_eq!(run(LIST, 0, b"", &a, &mut all).unwrap().1, 2u32.to_le_bytes());
        assert!(run(STORE, 0, &[0; MAX_RECORD + 1], &a, &mut all).is_err());
        assert!(run(STORE, 9, b"x", &a, &mut all).is_err());
    }

    #[test]
    fn a_broken_keyring_changes_nothing() {
        let (mut all, a) = (Memory::default(), folder("mxe", "/Applications/A.app"));
        // Version 0.5.7339 kept a list of the numbers as well.
        all.all.insert(format!("{a}/index"), vec![1, 0, 0, 0]);
        run(STORE, 0, b"one", &a, &mut all).unwrap();
        let before = all.all.clone();
        all.broken = true;
        for what in [LIST, LOAD, STORE, DELETE] {
            assert!(run(what, 1, b"x", &a, &mut all).is_err());
            assert!(what == LOAD || run(what, 0, b"x", &a, &mut all).is_err());
        }
        all.broken = false;
        assert_eq!(all.all, before);
        assert_eq!(run(LIST, 0, b"", &a, &mut all).unwrap().1, 1u32.to_le_bytes());
    }

    #[test]
    fn folders_differ_by_the_whole_path() {
        assert_ne!(folder("lxe", "/a/x"), folder("lxe", "/b/x"));
        assert_ne!(folder("lxe", "/a/x"), folder("mxe", "/a/x"));
        assert!(folder("mxe", "/Applications/Ä b.app").bytes().all(|b| b.is_ascii_alphanumeric() || b"/-_".contains(&b)));
    }
}
