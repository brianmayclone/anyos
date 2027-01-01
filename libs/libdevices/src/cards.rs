//! What anyOS remembers about the graphics card in each slot, see
//! `libwindrivers::attempts`. Nothing starts without a record that is safely on
//! the disk. The folder belongs to administrators.
use alloc::{format, string::String, vec::Vec};
use anyos_std::fs;
use libwindrivers::attempts::{self, Answer, Kept, Record, State};

const FOLDER: &str = "/System/Drivers/nt.cards";
/// Written by the kernel when the computer is switched off in order
const ENDED: &str = "/System/Drivers/nt.ended";
/// The kernel could not bring back a picture after the driver of the card that it names.
const DARK: &str = "/System/Drivers/nt.failed";
/// Beside a record: the user does not know yet that the driver was given up.
const NEWS: &str = ".news";
/// Beside a record: the driver whose picture somebody has confirmed, see `attempts::seen_line`
const SEEN: &str = ".seen";

fn there(path: &str) -> bool {
    fs::lstat(path, &mut [0; 7]) == 0
}
pub(crate) fn file([bus, slot, function]: [u8; 3]) -> String {
    format!("{FOLDER}/{bus:02x}-{slot:02x}-{function:x}")
}
fn place(name: &str) -> Option<[u8; 3]> {
    let mut parts = name.split('-').map(|p| u8::from_str_radix(p, 16).ok());
    let at = [parts.next()??, parts.next()??, parts.next()??];
    (file(at).rsplit('/').next() == Some(name)).then_some(at)
}
pub fn read(at: [u8; 3]) -> Kept {
    let path = file(at);
    match fs::read_to_vec(&path) {
        Ok(bytes) => Kept::of(Some(Some(&bytes))),
        // Only a file that is not there means that nothing has happened yet.
        Err(_) => Kept::of(if there(&path) { Some(None) } else { None }),
    }
}
/// The disk has it, which `sync` alone does not tell.
fn kept(path: &str) -> bool {
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return false;
    }
    let done = fs::fsync(fd as i32);
    fs::close(fd);
    done
}
/// True only if the record is on the disk.
pub fn write(at: [u8; 3], record: &Record) -> bool {
    let (path, text) = (file(at), record.text());
    if !there(FOLDER) {
        fs::mkdir(FOLDER);
    }
    let saved = fs::write_bytes(&path, text.as_bytes()).is_ok() && kept(&path);
    fs::sync();
    saved && fs::read_to_vec(&path).is_ok_and(|b| b == text.as_bytes())
}
/// Back to what was there before a start that did not happen
pub fn restore(at: [u8; 3], before: &Kept) -> bool {
    match before {
        Kept::Known(r) => write(at, r),
        _ => {
            fs::unlink(&file(at));
            fs::sync();
            !there(&file(at))
        }
    }
}
/// Remove a file for good
fn drop_file(path: &str) -> bool {
    if there(path) {
        fs::unlink(path);
        fs::sync();
    }
    !there(path)
}
/// Once at each start of anyOS, before any driver: what the last time says about
/// the drivers. False if that could not be noted, then nothing may start.
pub fn settle() -> bool {
    let in_order = there(ENDED);
    let darkened = there(DARK).then(|| fs::read_to_vec(DARK).unwrap_or_default());
    let mut good = true;
    for at in slots() {
        let name = file(at);
        let dark = darkened.as_ref().is_some_and(|text| attempts::darkened(text, name.rsplit('/').next().unwrap_or("")));
        let before = read(at);
        // After a dark screen it does not matter how the computer was switched off.
        let after = attempts::settle(&before, in_order && !dark);
        let record = match (after, before) {
            (Some(record), _) => record,
            // It was given up before the restart, but nobody could read that.
            (None, Kept::Known(r)) if dark && r.state == State::Failed => r,
            _ => continue,
        };
        good &= if dark || record.state == State::Failed { failed(at, &record) } else { write(at, &record) };
    }
    // The mark must not count for the next time too.
    good && drop_file(ENDED) && drop_file(DARK)
}
/// Give a driver up. The user learns of it at the next sign-in.
pub fn failed(at: [u8; 3], record: &Record) -> bool {
    let told = fs::write_bytes(&format!("{}{NEWS}", file(at)), b"x").is_ok();
    write(at, &record.with(State::Failed)) && told
}
/// Somebody has confirmed the picture of this driver on this card.
pub fn seen(at: [u8; 3], card: [u16; 2], sum: &[u8; 32]) -> bool {
    let line = attempts::seen_line(card, sum);
    fs::read_to_vec(&format!("{}{SEEN}", file(at))).is_ok_and(|b| b == line.as_bytes())
}
pub(crate) fn note_seen(at: [u8; 3], card: [u16; 2], sum: &[u8; 32]) -> bool {
    let path = format!("{}{SEEN}", file(at));
    fs::write_bytes(&path, attempts::seen_line(card, sum).as_bytes()).is_ok() && kept(&path) && seen(at, card, sum)
}
fn slots() -> Vec<[u8; 3]> {
    fs::read_dir(FOLDER).map_or_else(|_| Vec::new(), |all| all.filter_map(|e| place(&e.name)).collect())
}
/// Slots whose driver was given up since the last start, for one message
pub fn unreported() -> Vec<[u8; 3]> {
    slots().into_iter().filter(|at| there(&format!("{}{NEWS}", file(*at)))).collect()
}
pub fn mark_reported() {
    for at in unreported() {
        fs::unlink(&format!("{}{NEWS}", file(at)));
    }
}
/// The answer of the user for the stored version, see `attempts::answered`
pub fn answer(at: [u8; 3], card: [u16; 2], sum: [u8; 32], answer: Answer) -> bool {
    write(at, &attempts::answered(&read(at), card, sum, answer))
}
