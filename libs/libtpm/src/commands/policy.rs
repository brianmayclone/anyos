//! Policies: a chain of conditions, each of which changes a digest. An entity
//! opens if the digest ends up as the one that its maker chose.
use super::context::empty;
use super::{Call, Tpm};
use crate::codes::{handle, rc, tag, Blame, Rc};
use crate::crypto::{digest_size, hash, same};
use crate::pcr::Selection;
use crate::session::{Policy, Session};
use crate::wire::{Put, Reader};
use alloc::{vec, vec::Vec};

/// The session with its algorithm. `at` is the position of its handle.
fn session<'a>(tpm: &'a mut Tpm, call: &Call, at: usize) -> Rc<(&'a mut Session, u16)> {
    let session = tpm.sessions.get_mut(&call.handles[at]).ok_or(rc::VALUE).handle(at as u32 + 1)?;
    if session.policy.is_none() {
        return Err(rc::VALUE).handle(at as u32 + 1);
    }
    let alg = session.hash;
    Ok((session, alg))
}

fn state(session: &mut Session) -> Rc<&mut Policy> {
    session.policy.as_mut().ok_or(rc::MODE)
}

/// Adds the command and what it depends on to the digest.
fn extend(tpm: &mut Tpm, call: &Call, at: usize, parts: &[&[u8]]) -> Rc<()> {
    let (session, alg) = session(tpm, call, at)?;
    let policy = state(session)?;
    let code = call.code.to_be_bytes();
    let mut all: Vec<&[u8]> = vec![&policy.digest, &code];
    all.extend_from_slice(parts);
    policy.digest = hash(alg, &all);
    Ok(())
}

/// The two steps for everything that somebody else agreed to.
fn agreed(tpm: &mut Tpm, call: &Call, at: usize, name: &[u8], reference: &[u8]) -> Rc<()> {
    extend(tpm, call, at, &[name])?;
    let (session, alg) = session(tpm, call, at)?;
    let policy = state(session)?;
    policy.digest = hash(alg, &[&policy.digest, reference]);
    Ok(())
}

/// A value that can only be set once.
fn fix(slot: &mut Vec<u8>, value: &[u8]) -> Rc<()> {
    if !slot.is_empty() && slot != value {
        return Err(rc::CPHASH);
    }
    *slot = value.to_vec();
    Ok(())
}

/// What the commands with the consent of somebody have in common.
struct Consent {
    nonce: Vec<u8>,
    parameters: Vec<u8>,
    reference: Vec<u8>,
    seconds: i32,
}

impl Consent {
    fn read(r: &mut Reader) -> Rc<Self> {
        Ok(Self {
            nonce: r.limited(64).param(1)?,
            parameters: r.limited(64).param(2)?,
            reference: r.limited(64).param(3)?,
            seconds: r.u32().param(4)? as i32,
        })
    }

    /// Checks the session and applies the limits. Returns the end in time.
    fn apply(&self, tpm: &mut Tpm, call: &Call, at: usize) -> Rc<u64> {
        let now = tpm.time;
        let (session, alg) = session(tpm, call, at)?;
        if session.trial {
            return Ok(0);
        }
        if !self.nonce.is_empty() && self.nonce != session.nonce {
            return Err(rc::NONCE).param(1);
        }
        let mut end = 0;
        if self.seconds != 0 {
            let start = if self.nonce.is_empty() { 0 } else { session.started };
            end = start + self.seconds.unsigned_abs() as u64 * 1000;
            if end < now {
                return Err(rc::EXPIRED).param(4);
            }
        }
        if !self.parameters.is_empty() && self.parameters.len() != digest_size(alg) {
            return Err(rc::SIZE).param(2);
        }
        let policy = state(session)?;
        if !self.parameters.is_empty() {
            fix(&mut policy.parameters, &self.parameters)?;
        }
        shorten(policy, end);
        Ok(end)
    }

    /// With a negative time, the answer is a ticket for later sessions.
    fn ticket(&self, tpm: &Tpm, tag: u16, hierarchy: u32, name: &[u8], end: u64, out: &mut Vec<u8>) {
        if self.seconds < 0 && end != 0 && hierarchy != handle::NULL {
            let end = end.to_be_bytes();
            let proof = tpm.ticket(tag, hierarchy, &[
                &end, &tpm.null.proof, &self.parameters, &self.reference, name,
            ]);
            out.sized(&end).u16(tag).u32(hierarchy).sized(&proof);
        } else {
            out.sized(&[]).u16(tag).u32(handle::NULL).sized(&[]);
        }
    }
}

fn shorten(policy: &mut Policy, end: u64) {
    if end != 0 && (policy.expires == 0 || end < policy.expires) {
        policy.expires = end;
    }
}

pub fn secret(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let consent = Consent::read(&mut call.params)?;
    call.params.end()?;
    let end = consent.apply(tpm, call, 1)?;
    let name = call.names[0].clone();
    agreed(tpm, call, 1, &name, &consent.reference)?;
    let id = call.handles[0];
    let hierarchy = match handle::kind(id) {
        0x4000_0000 if id != handle::LOCKOUT => id,
        handle::TRANSIENT | handle::PERSISTENT => tpm.object(id).map_or(handle::NULL, |o| o.hierarchy),
        _ => handle::OWNER,
    };
    consent.ticket(tpm, tag::AUTH_SECRET, hierarchy, &name, end, &mut call.out);
    Ok(())
}

pub fn signed(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let consent = Consent::read(&mut call.params)?;
    let key = tpm.object(call.handles[0]).handle(1)?;
    let (name, hierarchy) = (key.name.clone(), key.hierarchy);
    let trial = tpm.sessions.get(&call.handles[1]).is_some_and(|session| session.trial);
    if !trial {
        // The hash of the signature also covers its conditions.
        let mut look = call.params;
        look.u16().param(5)?;
        let alg = look.u16().param(5)?;
        let seconds = consent.seconds.to_be_bytes();
        let digest = hash(alg, &[&consent.nonce, &seconds, &consent.parameters, &consent.reference]);
        super::crypt::verify(key, &digest, &mut call.params).param(5)?;
        call.params.end()?;
    }
    let end = consent.apply(tpm, call, 1)?;
    agreed(tpm, call, 1, &name, &consent.reference)?;
    consent.ticket(tpm, tag::AUTH_SIGNED, hierarchy, &name, end, &mut call.out);
    Ok(())
}

pub fn ticket(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let end = call.params.limited(8).param(1)?;
    let parameters = call.params.limited(64).param(2)?;
    let reference = call.params.limited(64).param(3)?;
    let name = call.params.limited(66).param(4)?;
    let (tag, hierarchy) = (call.params.u16().param(5)?, call.params.u32().param(5)?);
    let proof = call.params.limited(64).param(5)?;
    call.params.end()?;
    let known = [(tag::AUTH_SECRET, 0x151), (tag::AUTH_SIGNED, 0x160)];
    let code = known.iter().find(|(kind, _)| *kind == tag).ok_or(rc::TAG).param(5)?.1;
    let right = tpm.ticket(tag, hierarchy, &[&end, &tpm.null.proof, &parameters, &reference, &name]);
    if hierarchy == handle::NULL || right.is_empty() || !same(&proof, &right) {
        return Err(rc::TICKET).param(5);
    }
    let end = u64::from_be_bytes(end.try_into().map_err(|_| rc::SIZE).param(1)?);
    if end < tpm.time {
        return Err(rc::EXPIRED).param(1);
    }
    let policy = state(session(tpm, call, 0)?.0)?;
    if !parameters.is_empty() {
        fix(&mut policy.parameters, &parameters)?;
    }
    shorten(policy, end);
    // The digest is the same as with the consent itself.
    call.code = code;
    agreed(tpm, call, 0, &name, &reference)
}

pub fn or(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let count = call.params.u32().param(1)?;
    if !(2..=8).contains(&count) {
        return Err(rc::SIZE).param(1);
    }
    let digests = (0..count).map(|_| call.params.limited(64)).collect::<Rc<Vec<_>>>().param(1)?;
    call.params.end()?;
    let (session, alg) = session(tpm, call, 0)?;
    let trial = session.trial;
    let policy = state(session)?;
    if !trial && !digests.contains(&policy.digest) {
        return Err(rc::VALUE).param(1);
    }
    policy.digest = empty(alg);
    extend(tpm, call, 0, &digests.iter().map(Vec::as_slice).collect::<Vec<_>>())
}

pub fn registers(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let wanted = call.params.limited(64).param(1)?;
    let selection = Selection::read(&mut call.params).param(2)?.existing();
    call.params.end()?;
    let changes = tpm.pcrs.changes;
    let alg = session(tpm, call, 0)?.1;
    let mut digest = tpm.pcrs.digest(alg, &selection);
    let (session, _) = session(tpm, call, 0)?;
    let trial = session.trial;
    let policy = state(session)?;
    if trial {
        if !wanted.is_empty() {
            digest = wanted;
        }
    } else {
        if !wanted.is_empty() && wanted != digest {
            return Err(rc::VALUE).param(1);
        }
        if policy.registers.is_some_and(|before| before != changes) {
            return Err(rc::PCR_CHANGED);
        }
        policy.registers = Some(changes);
    }
    let mut list = Vec::new();
    selection.write(&mut list);
    extend(tpm, call, 0, &[&list, &digest])
}

pub fn locality(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let wanted = call.params.u8().param(1)?;
    call.params.end()?;
    let policy = state(session(tpm, call, 0)?.0)?;
    let both = match policy.locality {
        0 => wanted,
        before if before < 32 && wanted < 32 => before & wanted,
        before if before == wanted => wanted,
        _ => 0,
    };
    if both == 0 {
        return Err(rc::RANGE).param(1);
    }
    policy.locality = both;
    extend(tpm, call, 0, &[&[wanted]])
}

pub fn command_code(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let code = call.params.u32().param(1)?;
    call.params.end()?;
    if super::find(code).is_none() {
        return Err(rc::POLICY_CC).param(1);
    }
    let policy = state(session(tpm, call, 0)?.0)?;
    if policy.command.is_some_and(|before| before != code) {
        return Err(rc::VALUE).param(1);
    }
    policy.command = Some(code);
    extend(tpm, call, 0, &[&code.to_be_bytes()])
}

/// A digest that the command has to match exactly.
fn exact(tpm: &mut Tpm, call: &mut Call, pick: fn(&mut Policy) -> &mut Vec<u8>) -> Rc<()> {
    let digest = call.params.limited(64).param(1)?;
    call.params.end()?;
    let (session, alg) = session(tpm, call, 0)?;
    if digest.len() != digest_size(alg) {
        return Err(rc::SIZE).param(1);
    }
    fix(pick(state(session)?), &digest)?;
    extend(tpm, call, 0, &[&digest])
}

pub fn parameters(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    exact(tpm, call, |policy| &mut policy.parameters)
}

pub fn names(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    exact(tpm, call, |policy| &mut policy.names)
}

pub fn template(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    exact(tpm, call, |policy| &mut policy.template)
}

pub fn duplication(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let object = call.params.limited(66).param(1)?;
    let parent = call.params.limited(66).param(2)?;
    let include = call.params.flag().param(3)?;
    call.params.end()?;
    let (session, alg) = session(tpm, call, 0)?;
    let policy = state(session)?;
    if policy.command.is_some_and(|code| code != 0x14b) {
        return Err(rc::COMMAND_CODE);
    }
    fix(&mut policy.names, &hash(alg, &[&object, &parent]))?;
    policy.command = Some(0x14b);
    extend(tpm, call, 0, &[if include { &object } else { &[] }, &parent, &[include as u8]])
}

pub fn authorize(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let approved = call.params.limited(64).param(1)?;
    let reference = call.params.limited(64).param(2)?;
    let key = call.params.limited(66).param(3)?;
    let (kind, hierarchy) = (call.params.u16().param(4)?, call.params.u32().param(4)?);
    let proof = call.params.limited(64).param(4)?;
    call.params.end()?;
    let trial = session(tpm, call, 0)?.0.trial;
    if !trial {
        if state(session(tpm, call, 0)?.0)?.digest != approved {
            return Err(rc::VALUE).param(1);
        }
        let alg = Reader(&key).u16().param(3)?;
        let digest = hash(alg, &[&approved, &reference]);
        let right = tpm.ticket(tag::VERIFIED, hierarchy, &[&digest, &key]);
        if kind != tag::VERIFIED || hierarchy == handle::NULL || right.is_empty() || !same(&proof, &right) {
            return Err(rc::VALUE).param(4);
        }
    }
    let (session, alg) = session(tpm, call, 0)?;
    state(session)?.digest = empty(alg);
    agreed(tpm, call, 0, &key, &reference)
}

pub fn auth_value(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    let policy = state(session(tpm, call, 0)?.0)?;
    (policy.auth_value, policy.password) = (true, false);
    extend(tpm, call, 0, &[])
}

/// The digest is the same as with `auth_value`, so that both open the same.
pub fn password(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    let policy = state(session(tpm, call, 0)?.0)?;
    (policy.auth_value, policy.password) = (false, true);
    call.code = 0x16b;
    extend(tpm, call, 0, &[])
}

pub fn written(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let written = call.params.flag().param(1)?;
    call.params.end()?;
    let policy = state(session(tpm, call, 0)?.0)?;
    if policy.written.is_some_and(|before| before != written) {
        return Err(rc::VALUE).param(1);
    }
    policy.written = Some(written);
    extend(tpm, call, 0, &[&[written as u8]])
}

pub fn digest(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    let digest = state(session(tpm, call, 0)?.0)?.digest.clone();
    call.out.sized(&digest);
    Ok(())
}

pub fn restart(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    session(tpm, call, 0)?.0.restart();
    Ok(())
}

/// Compares two numbers of the same length as the operation asks.
fn compare(a: &[u8], b: &[u8], operation: u16) -> Rc<bool> {
    use core::cmp::Ordering::{Greater, Less};
    let negative = |value: &[u8]| value.first().is_some_and(|byte| byte & 0x80 != 0);
    let signed = match (negative(a), negative(b)) {
        (true, false) => Less,
        (false, true) => Greater,
        _ => a.cmp(b),
    };
    let unsigned = a.cmp(b);
    let bits = |wanted: fn(u8, u8) -> bool| a.iter().zip(b).all(|(a, b)| wanted(*a, *b));
    Ok(match operation {
        0 => a == b,
        1 => a != b,
        2 => signed == Greater,
        3 => unsigned == Greater,
        4 => signed == Less,
        5 => unsigned == Less,
        6 => signed != Less,
        7 => unsigned != Less,
        8 => signed != Greater,
        9 => unsigned != Greater,
        10 => bits(|a, b| a & b == b),
        11 => bits(|a, b| a & b == 0),
        _ => return Err(rc::VALUE),
    })
}

struct Comparison {
    operand: Vec<u8>,
    offset: u16,
    operation: u16,
}

impl Comparison {
    fn read(r: &mut Reader) -> Rc<Self> {
        let operand = r.limited(64).param(1)?;
        let (offset, operation) = (r.u16().param(2)?, r.u16().param(3)?);
        r.end()?;
        Ok(Self { operand, offset, operation })
    }

    fn holds(&self, data: &[u8]) -> Rc<()> {
        let start = self.offset as usize;
        let part = data.get(start..start + self.operand.len()).ok_or(rc::NV_RANGE)?;
        if compare(part, &self.operand, self.operation).param(3)? { Ok(()) } else { Err(rc::POLICY) }
    }

    fn digest(&self, alg: u16) -> Vec<u8> {
        hash(alg, &[&self.operand, &self.offset.to_be_bytes(), &self.operation.to_be_bytes()])
    }
}

pub fn nv(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let wanted = Comparison::read(&mut call.params)?;
    super::nv::may_read(tpm, call)?;
    let (session, alg) = session(tpm, call, 2)?;
    if !session.trial {
        let place = tpm.place(call.handles[1]).handle(2)?;
        place.may_read()?;
        wanted.holds(&place.data)?;
    }
    let name = call.names[1].clone();
    extend(tpm, call, 2, &[&wanted.digest(alg), &name])
}

pub fn counter_timer(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let wanted = Comparison::read(&mut call.params)?;
    let (session, alg) = session(tpm, call, 0)?;
    if !session.trial {
        let mut data = Vec::new();
        data.u64(tpm.time);
        super::basic::clock_info(tpm, &mut data);
        wanted.holds(&data)?;
    }
    extend(tpm, call, 0, &[&wanted.digest(alg)])
}
