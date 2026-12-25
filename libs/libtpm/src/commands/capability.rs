//! What this TPM can do and what it holds.
use super::{Call, Tpm, COMMANDS};
use crate::codes::{alg, curve, handle, rc, Blame, Rc};
use crate::nv;
use crate::pcr::{Pcrs, Selection, BANKS, COUNT};
use crate::session::{MAX_ACTIVE, MAX_LOADED};
use crate::state::MAX_PERSISTENT;
use crate::tpm::{MAX_MESSAGE, MAX_TRANSIENT};
use crate::wire::Put;
use alloc::{vec, vec::Vec};

/// Each algorithm with its uses: asymmetric, symmetric, hash, object,
/// signing, encrypting, method.
const ALGORITHMS: [(u16, u32); 20] = [
    (alg::RSA, 0x9),
    (alg::SHA1, 0x4),
    (alg::HMAC, 0x104),
    (alg::AES, 0x2),
    (alg::MGF1, 0x404),
    (alg::KEYEDHASH, 0x308),
    (alg::SHA256, 0x4),
    (alg::SHA384, 0x4),
    (alg::SHA512, 0x4),
    (alg::RSASSA, 0x101),
    (alg::RSAES, 0x201),
    (alg::RSAPSS, 0x101),
    (alg::OAEP, 0x201),
    (alg::ECDSA, 0x101),
    (alg::ECDH, 0x401),
    (alg::KDF1_56A, 0x404),
    (alg::KDF1_108, 0x404),
    (alg::ECC, 0x9),
    (alg::SYMCIPHER, 0x8),
    (alg::CFB, 0x202),
];

fn text(word: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*word)
}

/// Properties that never change, and those that do.
fn properties(tpm: &Tpm) -> Vec<(u32, u32)> {
    let mut list = vec![
        (0x100, text(b"2.0\0")),
        (0x101, 0),
        (0x102, 159),
        (0x103, 1),
        (0x104, 2026),
        (0x105, text(b"ANYO")),
        (0x106, text(b"anyO")),
        (0x107, text(b"S vT")),
        (0x108, text(b"PM\0\0")),
        (0x109, 0),
        (0x10a, 1),
        (0x10b, 1 << 16),
        (0x10c, 0),
        (0x10d, super::digest::MAX_BUFFER as u32),
        (0x10e, MAX_TRANSIENT as u32),
        (0x10f, MAX_PERSISTENT as u32),
        (0x110, MAX_LOADED as u32),
        (0x111, MAX_ACTIVE as u32),
        (0x112, COUNT as u32),
        (0x113, 3),
        (0x114, u32::MAX),
        (0x116, 0),
        (0x117, nv::MAX_SIZE as u32),
        (0x118, 0),
        (0x119, 1000),
        (0x11a, alg::SHA256 as u32),
        (0x11b, alg::AES as u32),
        (0x11c, 256),
        (0x11d, 255),
        (0x11e, MAX_MESSAGE as u32),
        (0x11f, MAX_MESSAGE as u32),
        (0x120, 64),
        (0x121, 2048),
        (0x122, 1024),
        (0x123, 1),
        (0x124, 0),
        (0x125, 105),
        (0x126, 0),
        (0x127, 0),
        (0x128, 0),
        (0x129, COMMANDS.len() as u32),
        (0x12a, COMMANDS.len() as u32),
        (0x12b, 0),
        (0x12c, super::digest::MAX_BUFFER as u32),
        (0x12d, 0),
    ];
    let saved = &tpm.saved;
    let guard = &saved.guard;
    let bit = |set: bool, at: u32| (set as u32) << at;
    let permanent = bit(!saved.owner.auth.is_empty(), 0)
        | bit(!saved.endorsement.auth.is_empty(), 1)
        | bit(!saved.lockout.auth.is_empty(), 2)
        | bit(saved.clear_disabled, 8)
        | bit(guard.failed >= guard.limit, 9)
        | bit(true, 10);
    let enabled = (0..4).fold(0, |bits, at| bits | bit(tpm.enabled[at as usize], at));
    let counters = saved.places.values().filter(|p| p.public.kind() == Ok(nv::Use::Counter)).count();
    let (loaded, active) = (tpm.sessions.len(), tpm.sessions.len() + tpm.stored.len());
    let free = tpm.slots.iter().filter(|slot| slot.is_none()).count();
    list.extend([
        (0x200, permanent),
        (0x201, enabled | bit(true, 31)),
        (0x202, saved.places.len() as u32),
        (0x203, loaded as u32),
        (0x204, (MAX_LOADED - loaded.min(MAX_LOADED)) as u32),
        (0x205, active as u32),
        (0x206, (MAX_ACTIVE - active.min(MAX_ACTIVE)) as u32),
        (0x207, free as u32),
        (0x208, saved.objects.len() as u32),
        (0x209, (MAX_PERSISTENT - saved.objects.len().min(MAX_PERSISTENT)) as u32),
        (0x20a, counters as u32),
        (0x20b, (nv::MAX_COUNT - saved.places.len().min(nv::MAX_COUNT)) as u32),
        (0x20c, 0),
        (0x20d, 2),
        (0x20e, guard.failed),
        (0x20f, guard.limit),
        (0x210, guard.recovery),
        (0x211, guard.lockout_recovery),
    ]);
    list
}

fn handles(tpm: &Tpm, from: u32) -> Rc<Vec<u32>> {
    Ok(match from >> 24 {
        0 => (0..COUNT as u32).collect(),
        1 => tpm.saved.places.keys().copied().filter(|id| tpm.place(*id).is_ok()).collect(),
        // Loaded sessions, and those that the guest keeps.
        2 => tpm.sessions.keys().copied().collect(),
        3 => tpm.stored.keys().copied().collect(),
        0x40 => vec![
            handle::OWNER,
            handle::NULL,
            handle::PASSWORD,
            handle::LOCKOUT,
            handle::ENDORSEMENT,
            handle::PLATFORM,
            handle::PLATFORM_NV,
        ],
        0x80 => (0..).zip(&tpm.slots).filter(|(_, slot)| slot.is_some()).map(|(at, _)| handle::TRANSIENT + at).collect(),
        0x81 => tpm.saved.objects.keys().copied().filter(|id| tpm.object(*id).is_ok()).collect(),
        _ => return Err(rc::HANDLE),
    })
}

/// Writes as many entries as fit and says whether there are more.
fn list<T>(out: &mut Vec<u8>, kind: u32, all: Vec<T>, count: usize, write: impl Fn(&mut Vec<u8>, &T)) {
    let count = count.min(all.len());
    out.u8((count < all.len()) as u8).u32(kind).u32(count as u32);
    all[..count].iter().for_each(|entry| write(out, entry));
}

pub fn get_capability(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let kind = call.params.u32().param(1)?;
    let from = call.params.u32().param(2)?;
    let count = call.params.u32().param(3)? as usize;
    call.params.end()?;
    let out = &mut call.out;
    match kind {
        0 => {
            let all = ALGORITHMS.iter().filter(|(id, _)| *id as u32 >= from).collect();
            list(out, kind, all, count.min(64), |out, (id, uses)| {
                out.u16(*id).u32(*uses);
            });
        }
        1 => {
            let mut all = handles(tpm, from).param(2)?;
            // Both kinds of sessions share their numbers.
            let past = |id: &u32| if matches!(from >> 24, 2 | 3) { id & 0xff_ffff >= from & 0xff_ffff } else { *id >= from };
            all.retain(past);
            list(out, kind, all, count.min(254), |out, id| {
                out.u32(*id);
            });
        }
        2 => {
            let all = COMMANDS.iter().filter(|command| command.code >= from).collect();
            list(out, kind, all, count.min(254), |out, command| {
                let answers = (command.answers_handle as u32) << 28;
                out.u32(command.code | command.traits | (command.handles as u32) << 25 | answers);
            });
        }
        // No command needs a person at the machine, and none is recorded.
        3 | 4 => list(out, kind, Vec::<u32>::new(), 0, |_, _| {}),
        5 => {
            out.u8(0).u32(kind);
            Selection(BANKS.iter().map(|bank| (*bank, 0xff_ffff)).collect()).write(out);
        }
        6 => {
            let mut all = properties(tpm);
            // An answer stays in one group of 256 properties.
            all.retain(|(id, _)| *id >= from && (from < 0x100 || id >> 8 == from >> 8));
            list(out, kind, all, count.min(127), |out, (id, value)| {
                out.u32(*id).u32(*value);
            });
        }
        7 => {
            let bits = |rule: &dyn Fn(usize) -> bool| {
                (0..COUNT).filter(|index| rule(*index)).fold(0u32, |bits, index| bits | 1 << index)
            };
            // Kept while the machine sleeps, then a pair for every locality.
            let mut groups = vec![(0, bits(&|_| true))];
            for locality in 0..5 {
                let id = 1 + 2 * locality as u32;
                groups.push((id, bits(&|index| Pcrs::may_extend(index, locality))));
                groups.push((id + 1, bits(&|index| Pcrs::may_reset(index, locality))));
            }
            groups.push((0x11, bits(&|index| !Pcrs::counts(index))));
            let all = groups.iter().filter(|(id, _)| *id >= from).collect();
            list(out, kind, all, count.min(64), |out, (id, bits)| {
                out.u32(*id).u8(3).raw(&bits.to_le_bytes()[..3]);
            });
        }
        8 => {
            let all = [curve::P256, curve::P384].into_iter().filter(|id| *id as u32 >= from).collect();
            list(out, kind, all, count, |out, id| {
                out.u16(*id);
            });
        }
        _ => return Err(rc::VALUE).param(1),
    }
    Ok(())
}
