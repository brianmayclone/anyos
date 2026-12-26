//! Finds symbols in `ico.pak`. `tools/symbols.py` describes the format and
//! `symbol.rs` draws what is found here.
//!
//! Only the list of names stays in memory. The drawing of a symbol is read
//! when it is needed; the libraries for windows keep the finished pictures.

use alloc::vec::Vec;
use core::cmp::Ordering;
use core::sync::atomic::{AtomicPtr, Ordering::*};

const PATH: &[u8] = b"/System/media/ico.pak";
const HEAD: usize = 20;
const ENTRY: usize = 16;
/// No drawing is near this size. A damaged pack must not ask for more.
const LARGEST: usize = 256 * 1024;

fn number(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

fn small(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}

/// Where the list of names ends and the drawings begin.
fn list_end(pack: &[u8]) -> Option<usize> {
    if pack.get(..4)? != b"IPAK" || small(pack, 4)? != 3 { return None; }
    number(pack, 16)
}

/// Place and length of a drawing in the file.
fn find(pack: &[u8], name: &[u8], filled: bool) -> Option<(usize, usize)> {
    let drawings = list_end(pack)?;
    let (areas, lines, names) = (small(pack, 6)?, small(pack, 8)?, number(pack, 12)?);
    let (mut low, mut high) = if filled { (0, areas) } else { (areas, areas + lines) };
    while low < high {
        let middle = (low + high) / 2;
        let entry = HEAD + middle * ENTRY;
        let start = names.checked_add(number(pack, entry)?)?;
        match name.cmp(pack.get(start..start.checked_add(small(pack, entry + 4)?)?)?) {
            Ordering::Less => high = middle,
            Ordering::Greater => low = middle + 1,
            Ordering::Equal => {
                return Some((drawings.checked_add(number(pack, entry + 8)?)?, number(pack, entry + 12)?));
            }
        }
    }
    None
}

/// The drawing of a symbol in a pack that is in memory.
pub fn lookup<'a>(pack: &'a [u8], name: &[u8], filled: bool) -> Option<&'a [u8]> {
    let (at, length) = find(pack, name, filled)?;
    pack.get(at..at.checked_add(length)?)
}

/// The list of names, read once. Threads that come first at the same time
/// read it twice, and one copy is dropped.
static LIST: AtomicPtr<Vec<u8>> = AtomicPtr::new(core::ptr::null_mut());

fn list() -> Option<&'static [u8]> {
    let mut list = LIST.load(Acquire);
    if list.is_null() {
        let end = list_end(&read(0, HEAD)?)?;
        if end > LARGEST * 4 { return None; }
        let new = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(read(0, end)?));
        list = match LIST.compare_exchange(core::ptr::null_mut(), new, AcqRel, Acquire) {
            Ok(_) => new,
            Err(first) => {
                drop(unsafe { alloc::boxed::Box::from_raw(new) });
                first
            }
        };
    }
    Some(unsafe { (*list).as_slice() })
}

/// The drawing of a symbol of the system.
pub fn load(name: &[u8], filled: bool) -> Option<Vec<u8>> {
    let (at, length) = find(list()?, name, filled)?;
    if length > LARGEST { return None; }
    read(at, length)
}

fn read(at: usize, length: usize) -> Option<Vec<u8>> {
    let file = crate::syscall::open(PATH);
    if file == u32::MAX { return None; }
    let mut data = alloc::vec![0; length];
    let mut done = 0;
    if at == 0 || crate::syscall::seek(file, at as u32) == at as u32 {
        while done < length {
            match crate::syscall::read(file, &mut data[done..]) {
                0 | u32::MAX => break,
                n => done += n as usize,
            }
        }
    }
    crate::syscall::close(file);
    (done == length).then_some(data)
}
