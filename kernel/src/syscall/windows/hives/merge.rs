//! `HKLM\SYSTEM` is the same key for programs with 32 and 64 bits. Earlier
//! versions kept two, and setup programs left keys in both. What only the one
//! for 32 bits has comes to the other, once. Nothing there is written over,
//! and the old keys stay. Interrupted, it begins again.
use super::disk::Disk;
use alloc::{string::String, vec, vec::Vec};
use libregstore::{Entry, Found};

const FROM: &str = "K800000023\\KSYSTEM";
const TO: &str = "K800000026\\KSYSTEM";
const LIST: usize = 64;

/// Returns how many keys and values that were.
pub(super) fn merge(disk: &Disk) -> Result<[u32; 2], u32> {
    let mut count = [0; 2];
    let time = |path: &str| match disk.read(|h| h.find(path.as_bytes())) {
        Ok(Found::Key { time, .. }) => Ok(Some(time)),
        Ok(_) | Err(2 | 3) => Ok(None),
        Err(e) => Err(e),
    };
    let Some(root) = time(FROM)? else { return Ok(count) };
    // The hive itself, if only programs with 32 bits have been here
    let hive = &TO[..TO.len() - "\\KSYSTEM".len()];
    if time(hive)?.is_none() {
        disk.change(0, || disk.commit(), |h| h.make(hive.as_bytes(), root))?;
    }
    let mut open = vec![(String::new(), root)];
    while let Some((below, time)) = open.pop() {
        let (from, to) = (alloc::format!("{FROM}{below}"), alloc::format!("{TO}{below}"));
        let list = alloc::format!("{from}\\S");
        let rights = match disk.read(|h| h.find(list.as_bytes())) {
            Ok(Found::Value { bytes }) => Some(bytes),
            Ok(_) | Err(2 | 3) => None,
            Err(e) => return Err(e),
        };
        let new = match disk.change(0, || disk.commit(), |h| h.make(to.as_bytes(), time)) {
            Ok(()) => true,
            Err(183) => false,
            Err(e) => return Err(e),
        };
        // Somebody else than an administrator may have written below a key
        // with its own rights. That does not get into a key that is there.
        if rights.is_some() && !new {
            continue;
        }
        count[0] += u32::from(new);
        let copy = |part: &[u8], bytes: usize| -> Result<bool, u32> {
            let path = |key: &str| [key.as_bytes(), b"\\", part].concat();
            let (source, target) = (path(&from), path(&to));
            let mut data = vec![0; bytes];
            let mut at = 0;
            while at < bytes {
                match disk.read(|h| h.read(&source, at, &mut data[at..]))? {
                    0 => return Err(1016),
                    n => at += n,
                }
            }
            match disk.change(bytes, || disk.commit(), |h| h.put(&target, [&data, &[]], true, time)) {
                Ok(()) => Ok(true),
                Err(183) => Ok(false),
                Err(e) => Err(e),
            }
        };
        // First the rights, so that the key is never open to more than before
        if let Some(bytes) = rights {
            copy(b"S", bytes)?;
        }
        for Entry { name, found, .. } in disk.read(|h| h.values(from.as_bytes()))? {
            if let Found::Value { bytes } = found {
                count[1] += u32::from(copy(&name, bytes)?);
            }
        }
        let mut after = Vec::new();
        loop {
            let keys = disk.read(|h| h.keys(from.as_bytes(), &after, LIST))?;
            for key in &keys {
                let (Ok(name), Found::Key { time, .. }) = (core::str::from_utf8(&key.name), key.found) else { continue };
                open.push((alloc::format!("{below}\\{name}"), time));
            }
            match keys.last() {
                Some(last) if keys.len() == LIST => after = last.name.clone(),
                _ => break,
            }
        }
    }
    Ok(count)
}
