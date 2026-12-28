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
/// For a second change in one step
const ROOM: usize = 1 << 17;

type Step<'a> = &'a mut dyn FnMut() -> Result<(), u32>;

enum Added {
    New,
    There,
    /// The key is there and has other rights.
    Closed,
}

fn content(disk: &Disk, path: &[u8], bytes: usize) -> Result<Vec<u8>, u32> {
    let mut data = vec![0; bytes];
    let mut at = 0;
    while at < bytes {
        match disk.read(|h| h.read(path, at, &mut data[at..]))? {
            0 => return Err(1016),
            n => at += n,
        }
    }
    Ok(data)
}
/// The access list of a key
fn rights(disk: &Disk, key: &str) -> Result<Option<Vec<u8>>, u32> {
    let path = alloc::format!("{key}\\S");
    match disk.read(|h| h.find(path.as_bytes())) {
        Ok(Found::Value { bytes }) => content(disk, path.as_bytes(), bytes).map(Some),
        Ok(_) | Err(2 | 3) => Ok(None),
        Err(e) => Err(e),
    }
}
/// Whether this is a service or something below one. The system starts these
/// programs with rights over the machine, and it never did so with those that
/// only 32-bit programs saw. If the key has rights of its own, or one above it,
/// an ordinary user could have put another program there.
fn is_service(below: &str) -> bool {
    const SERVICES: &str = "\\KCurrentControlSet\\KServices\\";
    below.get(..SERVICES.len()).is_some_and(|start| start.eq_ignore_ascii_case(SERVICES))
}

/// Makes the key together with its access list, so that no interruption leaves
/// one that is open to more than before. Somebody else than an administrator
/// may have written below a key with rights of its own. That does not get into
/// a key that is there, unless it has the same ones, as after an interruption.
fn add(disk: &Disk, from: &str, to: &str, time: u64, step: Step) -> Result<Added, u32> {
    step()?;
    let own = rights(disk, from)?;
    let list = alloc::format!("{to}\\S");
    let mut made = false;
    let result = disk.change(own.as_ref().map_or(0, |o| o.len() + ROOM), || disk.commit(), |h| {
        if !made {
            match h.make(to.as_bytes(), time)? {
                Ok(()) => made = true,
                no => return Ok(no),
            }
        }
        match &own {
            Some(own) => h.put(list.as_bytes(), [own, &[]], true, time),
            None => Ok(Ok(())),
        }
    });
    match result {
        Ok(()) => Ok(Added::New),
        Err(183) if !made => Ok(if own.is_none() || own == rights(disk, to)? { Added::There } else { Added::Closed }),
        Err(e) => {
            if made {
                disk.change(0, || disk.commit(), |h| h.remove(to.as_bytes(), time))?;
            }
            Err(e)
        }
    }
}

/// Returns how many keys and values that were.
pub(super) fn merge(disk: &Disk) -> Result<[u32; 2], u32> { steps(disk, &mut || Ok(())) }

/// `step` is asked before each change.
pub(super) fn steps(disk: &Disk, step: Step) -> Result<[u32; 2], u32> {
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
    // The third part: whether this key or one above it has an access list.
    let mut open = vec![(String::new(), root, false)];
    while let Some((below, time, above)) = open.pop() {
        let (from, to) = (alloc::format!("{FROM}{below}"), alloc::format!("{TO}{below}"));
        let listed = above || disk.read(|h| h.find(alloc::format!("{from}\\S").as_bytes())).is_ok();
        if listed && is_service(&below) {
            crate::serial_println!("wxe registry: 32-bit HKLM\\SYSTEM{} stays behind, others may have changed it", below);
            continue;
        }
        let new = match add(disk, &from, &to, time, step)? {
            Added::New => true,
            Added::There => false,
            Added::Closed => continue,
        };
        count[0] += u32::from(new);
        let mut copy = |part: &[u8], bytes: usize| -> Result<bool, u32> {
            let path = |key: &str| [key.as_bytes(), b"\\", part].concat();
            let data = content(disk, &path(&from), bytes)?;
            step()?;
            match disk.change(bytes, || disk.commit(), |h| h.put(&path(&to), [&data, &[]], true, time)) {
                Ok(()) => Ok(true),
                Err(183) => Ok(false),
                Err(e) => Err(e),
            }
        };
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
                open.push((alloc::format!("{below}\\{name}"), time, listed));
            }
            match keys.last() {
                Some(last) if keys.len() == LIST => after = last.name.clone(),
                _ => break,
            }
        }
    }
    Ok(count)
}
