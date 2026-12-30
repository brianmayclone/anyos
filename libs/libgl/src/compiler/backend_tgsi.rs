//! IR → TGSI text backend for virgl GPU acceleration.
//!
//! Translates the libgl IR instruction set into TGSI assembly text that
//! virglrenderer can compile on the host side.
//!
//! TGSI text format example:
//! ```text
//! VERT
//! DCL IN[0]
//! DCL OUT[0], POSITION
//! DCL OUT[1], GENERIC[0]
//! DCL CONST[0..3]
//! DCL TEMP[0..2]
//!   0: MOV TEMP[0], IN[0]
//!   1: DP4 OUT[0].x, CONST[0], TEMP[0]
//!   ...
//!   N: END
//! ```

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use super::ir::{Inst, Program, Reg};

/// Resolve sampler operands in the same first-use order as TGSI SAMP[n].
/// The returned values are linked uniform slots, not texture unit numbers.
/// Unit numbers are dynamic glUniform1i state and can change on each draw.
pub fn sampler_uniforms(prog: &Program) -> ([Option<u32>; 8], usize) {
    let mut regs = [u32::MAX; 8];
    let mut slots = [None; 8];
    let mut count = 0;
    for (i, op) in prog.instructions.iter().enumerate() {
        let Inst::TexSample(_, sampler, _) = *op else { continue; };
        if regs[..count].contains(&sampler) { continue; }
        if count == regs.len() { break; }
        regs[count] = sampler;
        let mut reg = sampler;
        for def in prog.instructions[..i].iter().rev() {
            match *def {
                Inst::LoadUniform(dst, slot) if dst == reg => {
                    slots[count] = Some(slot);
                    break;
                }
                Inst::Mov(dst, src) | Inst::Swizzle(dst, src, _, _)
                | Inst::WriteMask(dst, src, _) if dst == reg => reg = src,
                _ => {}
            }
        }
        count += 1;
    }
    (slots, count)
}

/// Which of these samplers read texture arrays.
pub fn sampler_arrays(prog: &Program) -> [bool; 8] {
    let mut regs = [u32::MAX; 8];
    let mut arrays = [false; 8];
    let mut count = 0;
    for op in &prog.instructions {
        let Inst::TexSample(_, sampler, _) = *op else { continue; };
        if count == regs.len() || regs[..count].contains(&sampler) { continue; }
        regs[count] = sampler;
        arrays[count] = prog.arrays.contains(&sampler);
        count += 1;
    }
    arrays
}

/// Compile an IR program to TGSI text.
///
/// `is_vertex`: true for vertex shader, false for fragment shader.
/// `num_samplers`: number of sampler uniforms (for SAMP declarations).
/// `const_base`: slot offset added to all CONST[] references (used to give FS its
///   correct position in the shared combined constant buffer; 0 for VS).
///
/// Returns the TGSI text as a String.
pub fn compile(program: &Program, is_vertex: bool, num_samplers: u32, const_base: u32) -> String {
    let mut ctx = TgsiCtx::new(program, is_vertex, num_samplers, const_base);
    ctx.emit_header();
    ctx.emit_declarations();
    ctx.emit_immediates();
    ctx.emit_body();
    ctx.emit_end();
    ctx.out
}

/// Registers whose four lanes always hold the same value, as those of
/// `float` variables do. Anything uncertain counts as a vector.
fn scalar_regs(prog: &Program) -> Vec<bool> {
    let mut scalar = Vec::new();
    scalar.resize(prog.num_regs as usize, true);
    let mut float_slots = Vec::new();
    for uni in &prog.uniforms {
        let slots = match uni.components { 9 => 3, 16 => 4, _ => 1 };
        for _ in 0..slots {
            float_slots.push(uni.components == 1);
        }
    }
    loop {
        let mut changed = false;
        for inst in &prog.instructions {
            let is = |r: &Reg| scalar[*r as usize];
            let (dst, same) = match inst {
                Inst::StorePosition(_) | Inst::StoreFragColor(_) | Inst::StorePointSize(_)
                | Inst::StoreVarying(_, _) | Inst::Discard | Inst::DiscardIf(_) => continue,
                Inst::LoadConst(d, v) => (d, v.iter().all(|x| x.to_bits() == v[0].to_bits())),
                Inst::LoadUniform(d, slot) => (d, float_slots.get(*slot as usize) == Some(&true)),
                Inst::LoadVarying(d, i) => (d, prog.varyings.get(*i as usize).is_some_and(|v| v.components == 1)),
                Inst::LoadAttribute(d, i) => (d, prog.attributes.get(*i as usize).is_some_and(|v| v.components == 1)),
                Inst::Dp3(d, _, _) | Inst::Dp4(d, _, _) | Inst::Length(d, _)
                | Inst::CmpLt(d, _, _) | Inst::CmpEq(d, _, _) => (d, true),
                Inst::Swizzle(d, s, lanes, count) => {
                    (d, *count == 1 || lanes.iter().all(|l| *l == lanes[0]) || is(s))
                }
                Inst::WriteMask(d, s, mask) => (d, *mask & 15 == 15 && is(s)),
                Inst::Mov(d, a) | Inst::Neg(d, a) | Inst::Abs(d, a) | Inst::Floor(d, a)
                | Inst::Fract(d, a) | Inst::Sqrt(d, a) | Inst::Rsqrt(d, a) | Inst::Sin(d, a)
                | Inst::Cos(d, a) | Inst::IntToFloat(d, a) | Inst::FloatToInt(d, a) => (d, is(a)),
                Inst::Add(d, a, b) | Inst::Sub(d, a, b) | Inst::Mul(d, a, b) | Inst::Div(d, a, b)
                | Inst::Min(d, a, b) | Inst::Max(d, a, b) | Inst::Pow(d, a, b)
                | Inst::Select(d, _, a, b) => (d, is(a) && is(b)),
                Inst::Clamp(d, a, b, c) | Inst::Mix(d, a, b, c) => (d, is(a) && is(b) && is(c)),
                Inst::Cross(d, _, _) | Inst::Normalize(d, _) | Inst::Reflect(d, _, _)
                | Inst::TexSample(d, _, _) | Inst::MatMul3(d, _, _) | Inst::MatMul4(d, _, _) => (d, false),
            };
            if !same && scalar[*dst as usize] {
                scalar[*dst as usize] = false;
                changed = true;
            }
        }
        if !changed {
            return scalar;
        }
    }
}

struct TgsiCtx<'a> {
    prog: &'a Program,
    is_vertex: bool,
    num_samplers: u32,
    out: String,
    /// Instruction counter for TGSI line numbering.
    pc: u32,
    /// Collected immediate values from LoadConst instructions.
    immediates: Vec<[f32; 4]>,
    /// Maps IR register → immediate index (if it was a LoadConst).
    imm_map: Vec<Option<u32>>,
    /// Number of TEMP registers needed.
    num_temps: u32,
    /// Number of CONST registers (uniform slots) used by this shader.
    num_consts: u32,
    /// Slot offset into the shared combined constant buffer.
    /// 0 for VS; = number of VS vec4 slots for FS.
    const_base: u32,
    /// Maps IR register → sampler unit index for TexSample.
    sampler_map: Vec<u32>,
    /// See `scalar_regs`.
    scalar: Vec<bool>,
}

impl<'a> TgsiCtx<'a> {
    fn emit_broadcast_x(&mut self, reg: Reg) {
        let dst = self.dst(reg);
        let src = swz(&dst, "xxxx");
        self.emit(&fmt2("MOV", &dst, &src));
    }

    fn new(prog: &'a Program, is_vertex: bool, num_samplers: u32, const_base: u32) -> Self {
        // Collect immediates from LoadConst instructions
        let mut immediates = Vec::new();
        let mut imm_map = Vec::new();
        imm_map.resize(prog.num_regs as usize, None);

        for inst in &prog.instructions {
            if let Inst::LoadConst(reg, vals) = inst {
                // Check if we already have this exact value
                let idx = immediates.iter().position(|v: &[f32; 4]| {
                    v[0] == vals[0] && v[1] == vals[1] && v[2] == vals[2] && v[3] == vals[3]
                });
                let idx = match idx {
                    Some(i) => i as u32,
                    None => {
                        let i = immediates.len() as u32;
                        immediates.push(*vals);
                        i
                    }
                };
                if (*reg as usize) < imm_map.len() {
                    imm_map[*reg as usize] = Some(idx);
                }
            }
        }

        // Remove registers from imm_map if they are written by any instruction
        // other than LoadConst (e.g. WriteMask modifies the register in-place,
        // so it can no longer be referenced as an IMM literal).
        for inst in &prog.instructions {
            let dst = match inst {
                Inst::LoadConst(_, _) => continue,
                Inst::StorePosition(_) | Inst::StoreFragColor(_)
                | Inst::StorePointSize(_) | Inst::StoreVarying(_, _)
                | Inst::Discard | Inst::DiscardIf(_) => continue,
                Inst::Mov(d, _) | Inst::Neg(d, _) | Inst::Abs(d, _)
                | Inst::Floor(d, _) | Inst::Fract(d, _) | Inst::Sqrt(d, _)
                | Inst::Rsqrt(d, _) | Inst::Sin(d, _) | Inst::Cos(d, _)
                | Inst::Normalize(d, _) | Inst::Length(d, _)
                | Inst::IntToFloat(d, _) | Inst::FloatToInt(d, _)
                | Inst::LoadVarying(d, _) | Inst::LoadUniform(d, _)
                | Inst::LoadAttribute(d, _) => *d,
                Inst::Add(d, _, _) | Inst::Sub(d, _, _) | Inst::Mul(d, _, _)
                | Inst::Div(d, _, _) | Inst::Dp3(d, _, _) | Inst::Dp4(d, _, _)
                | Inst::Cross(d, _, _) | Inst::Min(d, _, _) | Inst::Max(d, _, _)
                | Inst::Pow(d, _, _) | Inst::Reflect(d, _, _)
                | Inst::TexSample(d, _, _) | Inst::MatMul4(d, _, _)
                | Inst::MatMul3(d, _, _) | Inst::CmpLt(d, _, _)
                | Inst::CmpEq(d, _, _) => *d,
                Inst::Swizzle(d, _, _, _) | Inst::WriteMask(d, _, _) => *d,
                Inst::Clamp(d, _, _, _) | Inst::Mix(d, _, _, _)
                | Inst::Select(d, _, _, _) => *d,
            };
            if (dst as usize) < imm_map.len() {
                imm_map[dst as usize] = None;
            }
        }

        // Find the actual max CONST index referenced by LoadUniform instructions
        let mut max_const_idx = 0u32;
        let mut has_const = false;
        for inst in &prog.instructions {
            if let Inst::LoadUniform(_, idx) = inst {
                has_const = true;
                if *idx >= max_const_idx {
                    max_const_idx = *idx;
                }
            }
        }
        let num_consts = if has_const { max_const_idx + 1 } else { 0 };

        // Build sampler register → unit mapping from TexSample instructions
        let mut sampler_map = Vec::new();
        sampler_map.resize(prog.num_regs as usize, u32::MAX);
        let mut next_samp = 0u32;
        for inst in &prog.instructions {
            if let Inst::TexSample(_, samp_reg, _) = inst {
                // Unit zero is already occupied after the first sample.
                if sampler_map[*samp_reg as usize] == u32::MAX {
                    sampler_map[*samp_reg as usize] = next_samp;
                    next_samp += 1;
                }
            }
        }

        Self {
            prog,
            is_vertex,
            num_samplers: num_samplers.min(next_samp),
            out: String::with_capacity(4096),
            pc: 0,
            immediates,
            imm_map,
            // +1 extra TEMP for cross product scratch (avoids colliding with IR regs)
            num_temps: prog.num_regs + 1,
            num_consts,
            const_base,
            sampler_map,
            scalar: scalar_regs(prog),
        }
    }

    /// Roots, powers, sines and cosines only take one number in TGSI, GLSL
    /// has them for each component of a vector.
    fn emit_scalar_op(&mut self, op: &str, d: Reg, args: &[Reg]) {
        let vector = args.iter().any(|r| !self.scalar[*r as usize]);
        let dst = self.dst(d);
        let lanes: &[(&str, &str)] = if vector {
            &[(".x", "xxxx"), (".y", "yyyy"), (".z", "zzzz"), (".w", "wwww")]
        } else {
            &[("", "xxxx")]
        };
        for (mask, lane) in lanes {
            let to = format!("{dst}{mask}");
            let line = match args {
                [a, b] => fmt3(op, &to, &swz(&self.src(*a), lane), &swz(&self.src(*b), lane)),
                _ => fmt2(op, &to, &swz(&self.src(args[0]), lane)),
            };
            self.emit(&line);
        }
        if !vector {
            self.emit_broadcast_x(d);
        }
    }

    fn emit_header(&mut self) {
        if self.is_vertex {
            let _ = write!(self.out, "VERT\n");
        } else {
            let _ = write!(self.out, "FRAG\n");
        }
    }

    fn emit_declarations(&mut self) {
        if self.is_vertex {
            // Vertex inputs (attributes)
            for (i, _attr) in self.prog.attributes.iter().enumerate() {
                let _ = write!(self.out, "DCL IN[{}]\n", i);
            }
            // Outputs: position + varyings as GENERIC
            let _ = write!(self.out, "DCL OUT[0], POSITION\n");
            for (i, _v) in self.prog.varyings.iter().enumerate() {
                let _ = write!(self.out, "DCL OUT[{}], GENERIC[{}]\n", i + 1, i);
            }
        } else {
            // Fragment inputs (varyings from VS as GENERIC)
            for (i, _v) in self.prog.varyings.iter().enumerate() {
                let _ = write!(self.out, "DCL IN[{}], GENERIC[{}], PERSPECTIVE\n", i, i);
            }
            // Fragment output: COLOR
            let _ = write!(self.out, "DCL OUT[0], COLOR\n");
        }

        // Constant buffer (uniforms) — 2D syntax: CONST[buffer][range]
        // Declare the full range including the base offset so FS can access its
        // uniforms at const_base + local_slot within the shared combined buffer.
        if self.num_consts > 0 {
            let last_slot = self.const_base + self.num_consts - 1;
            if last_slot == 0 {
                let _ = write!(self.out, "DCL CONST[0][0]\n");
            } else {
                let _ = write!(self.out, "DCL CONST[0][0..{}]\n", last_slot);
            }
        }

        // Samplers
        for i in 0..self.num_samplers {
            let _ = write!(self.out, "DCL SAMP[{}]\n", i);
        }
        // Sampler views (for TEX instruction)
        let arrays = sampler_arrays(self.prog);
        for i in 0..self.num_samplers {
            let shape = if arrays.get(i as usize) == Some(&true) { "2D_ARRAY" } else { "2D" };
            let _ = write!(self.out, "DCL SVIEW[{}], {}, FLOAT\n", i, shape);
        }

        // Temporaries
        if self.num_temps > 0 {
            if self.num_temps == 1 {
                let _ = write!(self.out, "DCL TEMP[0]\n");
            } else {
                let _ = write!(self.out, "DCL TEMP[0..{}]\n", self.num_temps - 1);
            }
        }
    }

    fn emit_immediates(&mut self) {
        for imm in &self.immediates {
            let _ = write!(self.out, "IMM FLT32 {{ {}, {}, {}, {} }}\n",
                FmtFloat(imm[0]), FmtFloat(imm[1]),
                FmtFloat(imm[2]), FmtFloat(imm[3]));
        }
    }

    /// Format a source register reference.
    fn src(&self, reg: Reg) -> String {
        // Check if this register is an immediate
        if let Some(Some(imm_idx)) = self.imm_map.get(reg as usize) {
            let mut s = String::new();
            let _ = write!(s, "IMM[{}]", imm_idx);
            return s;
        }
        let mut s = String::new();
        let _ = write!(s, "TEMP[{}]", reg);
        s
    }

    /// Format a destination register reference.
    fn dst(&self, reg: Reg) -> String {
        let mut s = String::new();
        let _ = write!(s, "TEMP[{}]", reg);
        s
    }

    fn emit(&mut self, text: &str) {
        let _ = write!(self.out, "  {}: {}\n", self.pc, text);
        self.pc += 1;
    }

    fn emit_body(&mut self) {
        // A disabled material (shadow map, secondary rays, etc.) should
        // never issue its texture reads or calculate intersections. Lowering
        // provides nested half-open blocks with frozen scalar conditions.
        // Preserve the predicate on inner assignments unless this exact
        // branch already established it for all active fragments.
        let program = self.prog;
        let mut guards = program.guards.iter().filter(|g| g.start < g.end).peekable();
        let mut blocks: Vec<(usize, Reg)> = Vec::new();
        for (pc, inst) in program.instructions.iter().enumerate() {
            while blocks.last().is_some_and(|&(end, _)| end == pc) {
                blocks.pop();
                self.emit("ENDIF");
            }
            while let Some(guard) = guards.next_if(|guard| guard.start == pc) {
                let condition = self.src(guard.condition);
                self.emit(&format!("IF {condition}.xxxx"));
                blocks.push((guard.end, guard.condition));
            }
            if let Inst::Select(dst, condition, value, old) = *inst {
                if dst == old && blocks.last().is_some_and(|&(_, active)| active == condition) {
                    self.emit_inst(&Inst::Mov(dst, value));
                    continue;
                }
            }
            self.emit_inst(inst);
        }
        for _ in blocks {
            self.emit("ENDIF");
        }
    }

    fn emit_inst(&mut self, inst: &Inst) {
        match inst {
            Inst::LoadConst(_, _) => {
                // Handled via IMM declarations, no runtime instruction needed
            }

            Inst::Mov(d, s) => {
                let line = fmt2("MOV", &self.dst(*d), &self.src(*s));
                self.emit(&line);
            }

            Inst::Add(d, a, b) => {
                let line = fmt3("ADD", &self.dst(*d), &self.src(*a), &self.src(*b));
                self.emit(&line);
            }
            Inst::Sub(d, a, b) => {
                let line = fmt3("ADD", &self.dst(*d), &self.src(*a), &negate(&self.src(*b)));
                self.emit(&line);
            }
            Inst::Mul(d, a, b) => {
                let line = fmt3("MUL", &self.dst(*d), &self.src(*a), &self.src(*b));
                self.emit(&line);
            }
            Inst::Div(d, a, b) => {
                // TGSI RCP reads only the X component and broadcasts it.
                // Preserve four independent denominators, e.g. for ray
                // directions, just like the interpreter and SSE JIT do.
                let tmp = self.dst(*d);
                let divisor = self.src(*b);
                for (lane, swizzle) in [("x", "xxxx"), ("y", "yyyy"), ("z", "zzzz"), ("w", "wwww")] {
                    self.emit(&format!("RCP {tmp}.{lane}, {divisor}.{swizzle}"));
                }
                let line = fmt3("MUL", &tmp, &self.src(*a), &tmp);
                self.emit(&line);
            }
            Inst::Neg(d, s) => {
                let line = fmt2("MOV", &self.dst(*d), &negate(&self.src(*s)));
                self.emit(&line);
            }

            Inst::Dp3(d, a, b) => {
                let line = fmt3("DP3", &self.dst(*d), &self.src(*a), &self.src(*b));
                self.emit(&line);
                self.emit_broadcast_x(*d);
            }
            Inst::Dp4(d, a, b) => {
                let line = fmt3("DP4", &self.dst(*d), &self.src(*a), &self.src(*b));
                self.emit(&line);
                self.emit_broadcast_x(*d);
            }

            Inst::Cross(d, a, b) => {
                // Cross product: XPD was removed in later TGSI. Use MUL+SUB:
                // dst.xyz = a.yzx * b.zxy - a.zxy * b.yzx
                let dst = self.dst(*d);
                let sa = self.src(*a);
                let sb = self.src(*b);
                // Use the dedicated scratch TEMP (last register, beyond IR regs)
                let tmp_name = format!("TEMP[{}]", self.num_temps - 1);
                let line = fmt3("MUL", &dst, &swz(&sa, "yzxw"), &swz(&sb, "zxyw"));
                self.emit(&line);
                let line = fmt3("MUL", &tmp_name, &swz(&sa, "zxyw"), &swz(&sb, "yzxw"));
                self.emit(&line);
                let line = fmt3("ADD", &dst, &dst, &negate(&tmp_name));
                self.emit(&line);
            }

            Inst::Normalize(d, s) => {
                // normalize(v) = v * rsq(dp3(v,v))
                let dst = self.dst(*d);
                let src = self.src(*s);
                let line = fmt3("DP3", &dst, &src, &src);
                self.emit(&line);
                let line = fmt2("RSQ", &dst, &swz(&dst, "xxxx"));
                self.emit(&line);
                self.emit_broadcast_x(*d);
                let line = fmt3("MUL", &dst, &src, &dst);
                self.emit(&line);
            }
            Inst::Length(d, s) => {
                // length(v) = sqrt(dp3(v,v))
                let dst = self.dst(*d);
                let src = self.src(*s);
                let line = fmt3("DP3", &dst, &src, &src);
                self.emit(&line);
                let line = fmt2("SQRT", &dst, &swz(&dst, "xxxx"));
                self.emit(&line);
                self.emit_broadcast_x(*d);
            }

            Inst::Min(d, a, b) => {
                let line = fmt3("MIN", &self.dst(*d), &self.src(*a), &self.src(*b));
                self.emit(&line);
            }
            Inst::Max(d, a, b) => {
                let line = fmt3("MAX", &self.dst(*d), &self.src(*a), &self.src(*b));
                self.emit(&line);
            }
            Inst::Clamp(d, x, lo, hi) => {
                let dst = self.dst(*d);
                let line = fmt3("MAX", &dst, &self.src(*x), &self.src(*lo));
                self.emit(&line);
                let line = fmt3("MIN", &dst, &dst, &self.src(*hi));
                self.emit(&line);
            }
            Inst::Mix(d, a, b, t) => {
                // mix(a, b, t) = a + t * (b - a)  →  LRP dst, t, b, a
                // LRP dst, t, b, a = t*b + (1-t)*a = mix(a,b,t)
                let line = fmt4("LRP", &self.dst(*d), &self.src(*t), &self.src(*b), &self.src(*a));
                self.emit(&line);
            }

            Inst::Abs(d, s) => {
                let line = fmt2("MOV", &self.dst(*d), &abs(&self.src(*s)));
                self.emit(&line);
            }
            Inst::Floor(d, s) => {
                let line = fmt2("FLR", &self.dst(*d), &self.src(*s));
                self.emit(&line);
            }
            Inst::Fract(d, s) => {
                let line = fmt2("FRC", &self.dst(*d), &self.src(*s));
                self.emit(&line);
            }

            Inst::Pow(d, base, exp) => self.emit_scalar_op("POW", *d, &[*base, *exp]),
            Inst::Sqrt(d, s) => self.emit_scalar_op("SQRT", *d, &[*s]),
            Inst::Rsqrt(d, s) => self.emit_scalar_op("RSQ", *d, &[*s]),
            Inst::Sin(d, s) => self.emit_scalar_op("SIN", *d, &[*s]),
            Inst::Cos(d, s) => self.emit_scalar_op("COS", *d, &[*s]),

            Inst::Reflect(d, i, n) => {
                // reflect(I, N) = I - 2 * dot(N, I) * N
                let dst = self.dst(*d);
                let si = self.src(*i);
                let sn = self.src(*n);
                let line = fmt3("DP3", &dst, &sn, &si);
                self.emit(&line);
                let line = fmt3("MUL", &dst, &dst, &sn);
                self.emit(&line);
                let line = fmt3("ADD", &dst, &dst, &dst);
                self.emit(&line);
                let line = fmt3("ADD", &dst, &si, &negate(&dst));
                self.emit(&line);
            }

            Inst::TexSample(d, sampler, coord) => {
                // TEX dst, coord, SAMP[unit], 2D or 2D_ARRAY
                let dst = self.dst(*d);
                let coord_s = self.src(*coord);
                let unit = self.sampler_map.get(*sampler as usize).copied().unwrap_or(0);
                let mut line = String::new();
                let _ = write!(line, "TEX {}, {}, SAMP[{}], {}", dst, coord_s, unit,
                    if self.prog.arrays.contains(sampler) { "2D_ARRAY" } else { "2D" });
                self.emit(&line);
            }

            Inst::MatMul4(d, mat, vec) => {
                // Column-major mat4 * vec4:
                //   result = col0*v.x + col1*v.y + col2*v.z + col3*v.w
                // Matches JIT backend's emit_matmul4 convention.
                let dst = self.dst(*d);
                let sv = self.src(*vec);
                let col0 = format!("TEMP[{}]", mat);
                let col1 = format!("TEMP[{}]", mat + 1);
                let col2 = format!("TEMP[{}]", mat + 2);
                let col3 = format!("TEMP[{}]", mat + 3);
                self.emit(&fmt3("MUL", &dst, &col0, &swz(&sv, "xxxx")));
                self.emit(&fmt4("MAD", &dst, &col1, &swz(&sv, "yyyy"), &dst));
                self.emit(&fmt4("MAD", &dst, &col2, &swz(&sv, "zzzz"), &dst));
                self.emit(&fmt4("MAD", &dst, &col3, &swz(&sv, "wwww"), &dst));
            }
            Inst::MatMul3(d, mat, vec) => {
                // Column-major mat3 * vec3:
                //   result.xyz = col0*v.x + col1*v.y + col2*v.z
                let dst = self.dst(*d);
                let sv = self.src(*vec);
                let col0 = format!("TEMP[{}]", mat);
                let col1 = format!("TEMP[{}]", mat + 1);
                let col2 = format!("TEMP[{}]", mat + 2);
                self.emit(&fmt3("MUL", &dst, &col0, &swz(&sv, "xxxx")));
                self.emit(&fmt4("MAD", &dst, &col1, &swz(&sv, "yyyy"), &dst));
                self.emit(&fmt4("MAD", &dst, &col2, &swz(&sv, "zzzz"), &dst));
            }

            Inst::Swizzle(d, s, indices, count) => {
                // A scalar swizzle used in vector arithmetic broadcasts its
                // selected lane. The unused IR indices are padding zeros.
                let scalar = [indices[0]; 4];
                let indices = if *count == 1 { &scalar } else { indices };
                let comps = ["x", "y", "z", "w"];
                let swz_str = format!("{}{}{}{}",
                    comps[indices[0] as usize], comps[indices[1] as usize],
                    comps[indices[2] as usize], comps[indices[3] as usize]);
                let line = fmt2("MOV", &self.dst(*d), &swz(&self.src(*s), &swz_str));
                self.emit(&line);
            }

            Inst::WriteMask(d, s, mask) => {
                // Write specific components. TGSI uses write mask on dst.
                let comps = mask_to_str(*mask);
                let mut line = String::new();
                let _ = write!(line, "MOV {}.{}, {}", self.dst(*d), comps, self.src(*s));
                self.emit(&line);
            }

            Inst::CmpLt(d, a, b) => {
                // SLT dst, a, b  (dst = a < b ? 1.0 : 0.0)
                let line = fmt3("SLT", &self.dst(*d), &self.src(*a), &self.src(*b));
                self.emit(&line);
                self.emit_broadcast_x(*d);
            }
            Inst::CmpEq(d, a, b) => {
                // SEQ dst, a, b
                let line = fmt3("SEQ", &self.dst(*d), &self.src(*a), &self.src(*b));
                self.emit(&line);
                self.emit_broadcast_x(*d);
            }

            Inst::Select(d, cond, a, b) => {
                // CMP dst, -cond, a, b  (if cond < 0 then a else b)
                // But our Select is: cond != 0 ? a : b
                // Use: CMP dst, -cond, b, a → if (-cond < 0 i.e. cond > 0) → b... no.
                // TGSI CMP: dst = (src0 < 0) ? src1 : src2
                // We want: cond != 0 → a, else b
                // So: negate cond, CMP dst, -cond, a, b → if cond > 0 → a, if cond <= 0 → b
                // Close enough for typical use (cond is 0.0 or 1.0)
                let line = fmt4("CMP", &self.dst(*d), &negate(&self.src(*cond)), &self.src(*a), &self.src(*b));
                self.emit(&line);
            }

            Inst::IntToFloat(d, s) | Inst::FloatToInt(d, s) => {
                // TGSI: I2F / F2I, but for simplicity just MOV (GLES2 doesn't have real ints)
                let line = fmt2("MOV", &self.dst(*d), &self.src(*s));
                self.emit(&line);
            }

            Inst::StorePosition(s) => {
                let line = fmt2("MOV", "OUT[0]", &self.src(*s));
                self.emit(&line);
            }
            Inst::StoreFragColor(s) => {
                let line = fmt2("MOV", "OUT[0]", &self.src(*s));
                self.emit(&line);
            }
            Inst::StorePointSize(s) => {
                // Point size output — skip for now, most virgl contexts don't need it
                let _ = s;
            }

            Inst::LoadVarying(d, idx) => {
                if self.is_vertex {
                    // VS doesn't load varyings, they're outputs
                    let line = fmt2("MOV", &self.dst(*d), "TEMP[0]");
                    self.emit(&line);
                } else {
                    // FS: varyings are IN[idx]
                    let mut line = String::new();
                    let _ = write!(line, "MOV {}, IN[{}]", self.dst(*d), idx);
                    self.emit(&line);
                }
            }
            Inst::StoreVarying(idx, s) => {
                if self.is_vertex {
                    // VS: varyings are OUT[idx+1] (OUT[0] is POSITION)
                    let mut line = String::new();
                    let _ = write!(line, "MOV OUT[{}], {}", idx + 1, self.src(*s));
                    self.emit(&line);
                }
                // FS doesn't store varyings
            }

            Inst::LoadUniform(d, idx) => {
                let mut line = String::new();
                let abs_slot = self.const_base + idx;
                let _ = write!(line, "MOV {}, CONST[0][{}]", self.dst(*d), abs_slot);
                self.emit(&line);
            }

            Inst::LoadAttribute(d, idx) => {
                if self.is_vertex {
                    let mut line = String::new();
                    let _ = write!(line, "MOV {}, IN[{}]", self.dst(*d), idx);
                    self.emit(&line);
                }
            }

            Inst::DiscardIf(condition) => {
                // Both signed zeros compare equal to their negation. SNE
                // maps every other x to 1.0 without a zero immediate.
                let x = swz(&self.src(*condition), "xxxx");
                let tmp = format!("TEMP[{}]", self.num_temps - 1);
                self.emit(&fmt3("SNE", &tmp, &x, &negate(&x)));
                self.emit(&format!("KILL_IF -{tmp}.xxxx"));
            }
            Inst::Discard => {
                self.emit("KILL");
            }
        }
    }

    fn emit_end(&mut self) {
        let _ = write!(self.out, "  {}: END\n", self.pc);
    }
}

// ── Formatting helpers ────────────────────────────────────────────────────

fn fmt2(op: &str, dst: &str, src: &str) -> String {
    let mut s = String::new();
    let _ = write!(s, "{} {}, {}", op, dst, src);
    s
}

fn fmt3(op: &str, dst: &str, a: &str, b: &str) -> String {
    let mut s = String::new();
    let _ = write!(s, "{} {}, {}, {}", op, dst, a, b);
    s
}

fn fmt4(op: &str, dst: &str, a: &str, b: &str, c: &str) -> String {
    let mut s = String::new();
    let _ = write!(s, "{} {}, {}, {}, {}", op, dst, a, b, c);
    s
}

fn swz(reg: &str, components: &str) -> String {
    let mut s = String::new();
    let _ = write!(s, "{}.{}", reg, components);
    s
}

fn negate(reg: &str) -> String {
    let mut s = String::new();
    let _ = write!(s, "-{}", reg);
    s
}

fn abs(reg: &str) -> String {
    let mut s = String::new();
    let _ = write!(s, "|{}|", reg);
    s
}

fn mask_to_str(mask: u8) -> String {
    let mut s = String::new();
    if mask & 1 != 0 { s.push('x'); }
    if mask & 2 != 0 { s.push('y'); }
    if mask & 4 != 0 { s.push('z'); }
    if mask & 8 != 0 { s.push('w'); }
    if s.is_empty() { s.push_str("xyzw"); }
    s
}

/// Format a float for TGSI (always with decimal point).
struct FmtFloat(f32);

impl core::fmt::Display for FmtFloat {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.0 == 0.0 {
            write!(f, "0.0")
        } else if self.0 == 1.0 {
            write!(f, "1.0")
        } else if self.0 == -1.0 {
            write!(f, "-1.0")
        } else if self.0 == (self.0 as i32) as f32 {
            write!(f, "{}.0", self.0 as i32)
        } else {
            write!(f, "{}", self.0)
        }
    }
}
