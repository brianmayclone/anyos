//! Corrections from the maker for the port of a Realtek chip. A file holds
//! small steps: read, change and write registers, compare, jump and wait.
//! The format is known from the behaviour of the Linux driver. No code comes
//! from there.
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Port,
    /// The small processor of the MAC
    Mac,
}
/// What the steps work on
pub trait Target {
    fn read(&mut self, unit: Unit, reg: u16) -> u16;
    fn write(&mut self, unit: Unit, reg: u16, value: u16);
    fn wait_ms(&mut self, ms: u16);
    /// Nothing after this can reach the registers any more.
    fn failed(&self) -> bool;
}

#[derive(Clone, Copy)]
enum Step {
    Read(u16),
    Or(u16),
    And(u16),
    Use(Unit),
    ForgetReads,
    Write(u16, u16),
    WriteResult(u16),
    Wait(u16),
    /// Go on at this step
    Jump(usize),
    JumpAfterReads(u16, usize),
    JumpIfSame(u16, usize),
    JumpIfOther(u16, usize),
}

pub struct Patch(Vec<Step>);

/// Zero, 32 bytes of text, the start, the number of steps and a checksum
const HEAD: usize = 45;
/// Far more than any known file takes
const MOST_STEPS: usize = 100_000;
const MOST_WAIT_MS: u32 = 2000;

fn word(file: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(file.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

impl Patch {
    /// None if anything about the file is wrong, so a damaged one is not
    /// applied in part.
    pub fn read(file: &[u8]) -> Option<Self> {
        let steps = if word(file, 0)? == 0 {
            let sum = file.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
            if file.len() < HEAD || sum != 0 {
                return None;
            }
            let start = word(file, 36)? as usize;
            let bytes = (word(file, 40)? as usize).checked_mul(4)?;
            file.get(start..start.checked_add(bytes)?)?
        } else {
            // The older ones have no head.
            file
        };
        if steps.is_empty() || steps.len() % 4 != 0 {
            return None;
        }
        let count = steps.len() / 4;
        (0..count).map(|at| Self::step(word(steps, at * 4)?, at, count)).collect::<Option<_>>().map(Self)
    }

    fn step(code: u32, at: usize, count: usize) -> Option<Step> {
        let (value, reg) = (code as u16, (code >> 16 & 0xfff) as u16);
        let ahead = |skip: usize| Some(at + 1 + skip).filter(|to| *to < count);
        Some(match code >> 28 {
            0x0 => Step::Read(reg),
            0x1 => Step::Or(value),
            0x2 => Step::And(value),
            0x3 => Step::Jump(at.checked_sub(reg.into())?),
            0x4 if value < 2 => Step::Use(if value == 0 { Unit::Port } else { Unit::Mac }),
            0x7 => Step::ForgetReads,
            0x8 => Step::Write(reg, value),
            0x9 => Step::JumpAfterReads(value, ahead(1)?),
            0xa => Step::JumpIfSame(value, ahead(reg.into())?),
            0xb => Step::JumpIfOther(value, ahead(reg.into())?),
            0xc => Step::WriteResult(reg),
            0xd => Step::Jump(ahead(reg.into())?),
            0xe => Step::Wait(value),
            _ => return None,
        })
    }

    /// False if the port does not answer, or the steps go round in circles or
    /// wait for too long. The port must be reset then.
    pub fn apply(&self, target: &mut impl Target) -> bool {
        let (mut unit, mut result, mut reads) = (Unit::Port, 0, 0u16);
        let (mut next, mut waited) = (0, 0);
        for _ in 0..MOST_STEPS {
            if target.failed() || waited > MOST_WAIT_MS {
                return false;
            }
            let Some(step) = self.0.get(next) else {
                return true;
            };
            next += 1;
            match *step {
                Step::Read(reg) => {
                    result = target.read(unit, reg);
                    reads = reads.saturating_add(1);
                }
                Step::Or(value) => result |= value,
                Step::And(value) => result &= value,
                Step::Use(other) => unit = other,
                Step::ForgetReads => reads = 0,
                Step::Write(reg, value) => target.write(unit, reg, value),
                Step::WriteResult(reg) => target.write(unit, reg, result),
                Step::Wait(ms) => {
                    waited += u32::from(ms);
                    if waited <= MOST_WAIT_MS {
                        target.wait_ms(ms);
                    }
                }
                Step::Jump(to) => next = to,
                Step::JumpAfterReads(count, to) if reads == count => next = to,
                Step::JumpIfSame(value, to) if result == value => next = to,
                Step::JumpIfOther(value, to) if result != value => next = to,
                Step::JumpAfterReads(..) | Step::JumpIfSame(..) | Step::JumpIfOther(..) => {}
            }
        }
        false
    }
}
