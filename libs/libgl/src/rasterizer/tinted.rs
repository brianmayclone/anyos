//! Fragment programs that only multiply a picture by a colour of the corners:
//! text, icons and windows of most programs. They are found by what their
//! instructions do, whatever the names in them are, and drawn without running
//! them. The result is the same to the last bit.

use crate::compiler::ir::{Inst, Program};
use crate::state::MAX_TEXTURE_UNITS;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tinted {
    pub texture: u32,
    /// Interpolated values with the place in the picture and with the colour.
    pub place: usize,
    pub color: usize,
}

/// What one component of a register holds.
#[derive(Clone, Copy, PartialEq)]
enum Lane {
    Other,
    Uniform(u32),
    Varying(u32, u8),
    /// Of the picture at a uniform sampler and a varying.
    Texel(u32, u32, u8),
    Product([u32; 2], u32, u8),
}

const MAX_REGS: usize = 32;
const MAX_STEPS: usize = 32;

impl Tinted {
    pub fn of(program: &Program, uniforms: &[[f32; 4]], bound: &[u32; MAX_TEXTURE_UNITS]) -> Option<Tinted> {
        let ([sampler, place], color) = product(program)?;
        let unit = uniforms.get(sampler as usize)?[0] as usize;
        let texture = *bound.get(unit).filter(|id| **id != 0)?;
        Some(Tinted { texture, place: place as usize, color: color as usize })
    }
}

/// Sampler, varying of the place and varying of the colour.
fn product(program: &Program) -> Option<([u32; 2], u32)> {
    let steps = &program.instructions;
    if steps.len() > MAX_STEPS || program.num_regs as usize > MAX_REGS || !program.guards.is_empty() || !program.arrays.is_empty() {
        return None;
    }
    let (last, steps) = steps.split_last()?;
    let Inst::StoreFragColor(out) = *last else { return None };
    let mut regs = [[Lane::Other; 4]; MAX_REGS];
    const LANES: [u8; 4] = [0, 1, 2, 3];
    for step in steps {
        let (to, value) = match *step {
            Inst::LoadConst(to, _) => (to, [Lane::Other; 4]),
            Inst::LoadUniform(to, i) => (to, [Lane::Uniform(i), Lane::Other, Lane::Other, Lane::Other]),
            Inst::LoadVarying(to, i) => (to, LANES.map(|lane| Lane::Varying(i, lane))),
            Inst::Mov(to, from) => (to, *regs.get(from as usize)?),
            Inst::Swizzle(to, from, lanes, count) => {
                let from = regs.get(from as usize)?;
                (to, LANES.map(|i| if i < count { from[usize::from(lanes[usize::from(i)] & 3)] } else { Lane::Other }))
            }
            Inst::WriteMask(to, from, mask) => {
                let (old, new) = (regs.get(to as usize)?, regs.get(from as usize)?);
                (to, LANES.map(|i| if mask >> i & 1 != 0 { new[usize::from(i)] } else { old[usize::from(i)] }))
            }
            Inst::TexSample(to, sampler, at) => {
                let (Lane::Uniform(sampler), at) = (regs.get(sampler as usize)?[0], regs.get(at as usize)?) else { return None };
                let (Lane::Varying(place, 0), Lane::Varying(same, 1)) = (at[0], at[1]) else { return None };
                if place != same {
                    return None;
                }
                (to, LANES.map(|lane| Lane::Texel(sampler, place, lane)))
            }
            Inst::Mul(to, a, b) => {
                let (a, b) = (regs.get(a as usize)?, regs.get(b as usize)?);
                (to, LANES.map(|i| match (a[usize::from(i)], b[usize::from(i)]) {
                    (Lane::Texel(s, p, l), Lane::Varying(c, k)) | (Lane::Varying(c, k), Lane::Texel(s, p, l)) if l == k => Lane::Product([s, p], c, l),
                    _ => Lane::Other,
                }))
            }
            _ => return None,
        };
        *regs.get_mut(to as usize)? = value;
    }
    let out = regs.get(out as usize)?;
    let Lane::Product(picture, color, 0) = out[0] else { return None };
    (LANES.iter().all(|&i| out[usize::from(i)] == Lane::Product(picture, color, i))).then_some((picture, color))
}
