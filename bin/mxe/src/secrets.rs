//! Passwords of a program, kept in the anyOS keyring. The program asks through
//! shared memory and waits for word 0, so the answer cannot mix with events.
//!
//! Word 0 is the state, word 1 a number, word 2 the length of the data that
//! begins at word 4. `system/mxe/appkit/display.c` is the other side.
use anyos_std::{env, net::LxeBuffer, String, Vec};
use core::sync::atomic::Ordering::*;
use libkeyring::records::{self, MAX_RECORD};

const DATA: usize = 4;
pub const BYTES: usize = DATA * 4 + MAX_RECORD;
const DONE: u32 = 1;
const FAILED: u32 = 2;
/// Not for this program: it keeps its passwords in memory.
const NOT_KEPT: u32 = 3;
/// From here on the program waits for as long as it takes. Before, it may give
/// up, which it says in the same word. Then nothing may happen any more.
const BEGUN: u32 = 4;

/// Where the passwords of a program belong. Only for installed ones, as nobody
/// can replace those without the consent of the user, and only with the
/// libraries of the system.
pub fn folder(program: &str) -> Option<String> {
    let mut own = [0u8; 2];
    if !matches!(env::get("MXE_ROOT", &mut own), 0 | u32::MAX) {
        return None;
    }
    Some(records::folder("mxe", bundle(program)?))
}

/// The bundle of such a program.
pub fn installed(program: &str) -> Option<&str> {
    folder(program).and(bundle(program))
}

fn bundle(program: &str) -> Option<&str> {
    let rest = program.strip_prefix("/Applications/")?;
    if rest.split('/').any(|part| matches!(part, "" | "." | "..")) {
        return None;
    }
    let end = program.find(".app/")? + 4;
    Some(&program[..end])
}

pub fn answer(folder: Option<&str>, buffer: &LxeBuffer, what: u8, number: u32, length: usize) {
    let words = buffer.words();
    if words.len() < BYTES / 4 {
        return;
    }
    if words[0].compare_exchange(0, BEGUN, AcqRel, Acquire).is_err() {
        return;
    }
    let state = match folder {
        None => NOT_KEPT,
        Some(_) if length > MAX_RECORD => FAILED,
        Some(folder) => {
            let mut data: Vec<u8> = words[DATA..DATA + length.div_ceil(4)].iter().flat_map(|w| w.load(Relaxed).to_le_bytes()).collect();
            data.truncate(length);
            match records::run(what, number, &data, folder, &mut libkeyring::System) {
                Ok((value, data)) if data.len() <= MAX_RECORD => {
                    for (word, bytes) in words[DATA..].iter().zip(data.chunks(4)) {
                        let mut four = [0; 4];
                        four[..bytes.len()].copy_from_slice(bytes);
                        word.store(u32::from_le_bytes(four), Relaxed);
                    }
                    words[1].store(value, Relaxed);
                    words[2].store(data.len() as u32, Relaxed);
                    DONE
                }
                _ => FAILED,
            }
        }
    };
    words[0].store(state, Release);
}
