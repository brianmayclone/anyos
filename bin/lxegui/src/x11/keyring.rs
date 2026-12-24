//! `ANYOS-KEYRING`: lets the Secret Service of a Linux program keep its
//! records in the anyOS keyring. See bin/lxe/linux/secrets.
//!
//! Every program has records of its own. An index lists their numbers,
//! because the keyring only finds secrets by name.

use super::protocol::{error, id, put32, reply};
use alloc::{format, string::String, vec::Vec};

pub(super) const OPCODE: u8 = 158;
pub(super) const NAME: &[u8] = b"ANYOS-KEYRING";
/// The keyring takes no larger secret.
const MAX_RECORD: usize = 16 * 1024;

pub(super) struct Failed;

pub(super) trait Records {
    /// `None` when there is no such record.
    fn load(&mut self, name: &str) -> Result<Option<Vec<u8>>, Failed>;
    fn store(&mut self, name: &str, data: &[u8]) -> Result<(), Failed>;
    fn delete(&mut self, name: &str) -> Result<(), Failed>;
}

/// A name that is valid in the keyring and differs for every program path.
fn folder(program: &str) -> String {
    let hash = program.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    let name: String = program.rsplit('/').next().unwrap_or("").chars().take(40)
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    format!("lxe/{name}-{hash:016x}")
}

fn index(folder: &str, records: &mut impl Records) -> Result<Vec<u32>, Failed> {
    let data = records.load(&format!("{folder}/index"))?.unwrap_or_default();
    Ok(data.chunks_exact(4).map(|n| id(n, 0)).collect())
}

fn save_index(folder: &str, records: &mut impl Records, ids: &[u32]) -> Result<(), Failed> {
    let data: Vec<u8> = ids.iter().flat_map(|n| n.to_le_bytes()).collect();
    if data.len() > MAX_RECORD {
        return Err(Failed);
    }
    records.store(&format!("{folder}/index"), &data)
}

/// The value and the data of a successful answer.
fn run(minor: u8, number: u32, data: &[u8], folder: &str, records: &mut impl Records) -> Result<(u32, Vec<u8>), Failed> {
    let mut ids = index(folder, records)?;
    let known = ids.contains(&number);
    let name = |number| format!("{folder}/{number}");
    match minor {
        0 => Ok((0, ids.iter().flat_map(|n| n.to_le_bytes()).collect())),
        1 if known => Ok((number, records.load(&name(number))?.ok_or(Failed)?)),
        2 if (known || number == 0) && data.len() <= MAX_RECORD => {
            let number = if known { number } else { ids.iter().max().map_or(Some(1), |n| n.checked_add(1)).ok_or(Failed)? };
            records.store(&name(number), data)?;
            if !known {
                ids.push(number);
                save_index(folder, records, &ids)?;
            }
            Ok((number, Vec::new()))
        }
        3 if known => {
            ids.retain(|n| *n != number);
            save_index(folder, records, &ids)?;
            records.delete(&name(number))?;
            Ok((number, Vec::new()))
        }
        _ => Err(Failed),
    }
}

pub(super) fn answer(seq: u16, b: &[u8], program: &str, records: &mut impl Records) -> Vec<u8> {
    if b.len() < 12 || b.len() - 12 != (id(b, 8) as usize).next_multiple_of(4) {
        return error(seq, 16, OPCODE, 0).to_vec();
    }
    let data = &b[12..12 + id(b, 8) as usize];
    let Ok((value, data)) = run(b[1], id(b, 4), data, &folder(program), records) else {
        return reply(seq, 0);
    };
    let mut out = reply(seq, data.len());
    out[1] = 1;
    put32(&mut out, 8, value);
    put32(&mut out, 12, data.len() as u32);
    out[32..32 + data.len()].copy_from_slice(&data);
    out
}
