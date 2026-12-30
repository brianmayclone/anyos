//! IR → SPIR-V for graphics drivers that draw through Vulkan.
//!
//! Every register is a `vec4` variable of the function, as in the TGSI
//! backend. Drivers turn those into values themselves. The interface of the
//! result, which the Vulkan driver relies on:
//!
//! - Set 0, binding 0: the uniforms of both stages, one `vec4` for each slot.
//! - Set 1, binding n: sampler n, in the order of `sampler_uniforms`.
//! - Attributes and varyings: location n for the n-th, always `vec4`.
//! - Clip space is that of OpenGL with a depth of -w to w. The vertex shader
//!   brings the depth to 0 to w; up stays up through the viewport.

use alloc::vec;
use alloc::vec::Vec;

use super::ir::{Inst, Program, Reg};

// Opcodes
const EXT_INST_IMPORT: u32 = 11;
const EXT_INST: u32 = 12;
const MEMORY_MODEL: u32 = 14;
const ENTRY_POINT: u32 = 15;
const EXECUTION_MODE: u32 = 16;
const CAPABILITY: u32 = 17;
const TYPE_VOID: u32 = 19;
const TYPE_BOOL: u32 = 20;
const TYPE_INT: u32 = 21;
const TYPE_FLOAT: u32 = 22;
const TYPE_VECTOR: u32 = 23;
const TYPE_IMAGE: u32 = 25;
const TYPE_SAMPLED_IMAGE: u32 = 27;
const TYPE_ARRAY: u32 = 28;
const TYPE_STRUCT: u32 = 30;
const TYPE_POINTER: u32 = 32;
const TYPE_FUNCTION: u32 = 33;
const CONSTANT: u32 = 43;
const CONSTANT_COMPOSITE: u32 = 44;
const CONSTANT_NULL: u32 = 46;
const FUNCTION: u32 = 54;
const FUNCTION_END: u32 = 56;
const VARIABLE: u32 = 59;
const LOAD: u32 = 61;
const STORE: u32 = 62;
const ACCESS_CHAIN: u32 = 65;
const DECORATE: u32 = 71;
const MEMBER_DECORATE: u32 = 72;
const VECTOR_SHUFFLE: u32 = 79;
const COMPOSITE_CONSTRUCT: u32 = 80;
const COMPOSITE_EXTRACT: u32 = 81;
const COMPOSITE_INSERT: u32 = 82;
const SAMPLE_IMPLICIT: u32 = 87;
const F_NEGATE: u32 = 127;
const F_ADD: u32 = 129;
const F_SUB: u32 = 131;
const F_MUL: u32 = 133;
const F_DIV: u32 = 136;
const VECTOR_TIMES_SCALAR: u32 = 142;
const DOT: u32 = 148;
const SELECT: u32 = 169;
const F_EQUAL: u32 = 180;
const F_LESS: u32 = 184;
const F_GREATER: u32 = 186;
const F_NOT_EQUAL: u32 = 183;
const SELECTION_MERGE: u32 = 247;
const LABEL: u32 = 248;
const BRANCH: u32 = 249;
const BRANCH_CONDITIONAL: u32 = 250;
const KILL: u32 = 252;
const RETURN: u32 = 253;

// GLSL.std.450
const TRUNC: u32 = 3;
const ABS: u32 = 4;
const FLOOR: u32 = 8;
const FRACT: u32 = 10;
const SIN: u32 = 13;
const COS: u32 = 14;
const POW: u32 = 26;
const SQRT: u32 = 31;
const INVERSE_SQRT: u32 = 32;
const MIN: u32 = 37;
const MAX: u32 = 40;
const MIX: u32 = 46;

// Storage classes
const UNIFORM_CONSTANT: u32 = 0;
const INPUT: u32 = 1;
const UNIFORM: u32 = 2;
const OUTPUT: u32 = 3;
const LOCAL: u32 = 7;

const SAMPLERS: usize = 8;

/// The program as the words of a SPIR-V 1.0 module.
pub fn compile(program: &Program, is_vertex: bool) -> Vec<u32> {
    let mut m = Module::new(program, is_vertex);
    m.body(program);
    m.finish()
}

fn put(to: &mut Vec<u32>, op: u32, args: &[u32]) {
    to.push((args.len() as u32 + 1) << 16 | op);
    to.extend_from_slice(args);
}

struct Module {
    is_vertex: bool,
    next: u32,
    decorations: Vec<u32>,
    globals: Vec<u32>,
    locals: Vec<u32>,
    code: Vec<u32>,
    /// Constants there are already, by their bits.
    floats: Vec<(u32, u32)>,
    ints: Vec<(u32, u32)>,
    vectors: Vec<([u32; 4], u32)>,
    /// Inputs and outputs, which the entry point has to name.
    interface: Vec<u32>,
    regs: Vec<u32>,
    inputs: Vec<u32>,
    varyings: Vec<u32>,
    /// By register, with whether it is an array.
    samplers: Vec<(Reg, u32, bool)>,
    glsl: u32,
    void: u32,
    boolean: u32,
    bools: u32,
    int: u32,
    float: u32,
    vec2: u32,
    vec3: u32,
    vec4: u32,
    zero: u32,
    main: u32,
    uniforms: u32,
    uniform_at: u32,
    local_at: u32,
    position: u32,
    point_size: u32,
    color: u32,
    image: [u32; 2],
}

impl Module {
    fn new(program: &Program, is_vertex: bool) -> Self {
        let mut m = Module {
            is_vertex,
            next: 1,
            decorations: vec![],
            globals: vec![],
            locals: vec![],
            code: vec![],
            floats: vec![],
            ints: vec![],
            vectors: vec![],
            interface: vec![],
            regs: vec![0; program.num_regs as usize],
            inputs: vec![],
            varyings: vec![],
            samplers: vec![],
            glsl: 0, void: 0, boolean: 0, bools: 0, int: 0, float: 0, vec2: 0, vec3: 0, vec4: 0,
            zero: 0, main: 0, uniforms: 0, uniform_at: 0, local_at: 0, position: 0, point_size: 0,
            color: 0, image: [0; 2],
        };
        m.glsl = m.id();
        m.main = m.id();
        m.void = m.global(TYPE_VOID, &[]);
        m.boolean = m.global(TYPE_BOOL, &[]);
        m.bools = m.global(TYPE_VECTOR, &[m.boolean, 4]);
        m.int = m.global(TYPE_INT, &[32, 0]);
        m.float = m.global(TYPE_FLOAT, &[32]);
        m.vec2 = m.global(TYPE_VECTOR, &[m.float, 2]);
        m.vec3 = m.global(TYPE_VECTOR, &[m.float, 3]);
        m.vec4 = m.global(TYPE_VECTOR, &[m.float, 4]);
        m.zero = m.typed(CONSTANT_NULL, m.vec4, &[]);
        m.local_at = m.global(TYPE_POINTER, &[LOCAL, m.vec4]);
        m.interface_variables(program);
        m.uniform_block(program);
        m.sampler_variables(program);
        m
    }

    fn id(&mut self) -> u32 {
        self.next += 1;
        self.next - 1
    }

    /// A type or another global whose result comes first.
    fn global(&mut self, op: u32, args: &[u32]) -> u32 {
        let id = self.id();
        self.globals.push((args.len() as u32 + 2) << 16 | op);
        self.globals.push(id);
        self.globals.extend_from_slice(args);
        id
    }

    /// A global value, whose type comes before the result.
    fn typed(&mut self, op: u32, kind: u32, args: &[u32]) -> u32 {
        let id = self.id();
        self.globals.extend_from_slice(&[(args.len() as u32 + 3) << 16 | op, kind, id]);
        self.globals.extend_from_slice(args);
        id
    }

    fn variable(&mut self, kind: u32, class: u32) -> u32 {
        let pointer = self.global(TYPE_POINTER, &[class, kind]);
        self.typed(VARIABLE, pointer, &[class])
    }

    fn decorate(&mut self, id: u32, args: &[u32]) {
        self.decorations.push((args.len() as u32 + 2) << 16 | DECORATE);
        self.decorations.push(id);
        self.decorations.extend_from_slice(args);
    }

    fn located(&mut self, class: u32, location: u32) -> u32 {
        let id = self.variable(self.vec4, class);
        self.decorate(id, &[30, location]);
        self.interface.push(id);
        id
    }

    fn built_in(&mut self, kind: u32, which: u32) -> u32 {
        let id = self.variable(kind, OUTPUT);
        self.decorate(id, &[11, which]);
        self.interface.push(id);
        id
    }

    fn interface_variables(&mut self, program: &Program) {
        let class = if self.is_vertex { OUTPUT } else { INPUT };
        for i in 0..program.varyings.len() as u32 {
            let id = self.located(class, i);
            self.varyings.push(id);
        }
        if self.is_vertex {
            for i in 0..program.attributes.len() as u32 {
                let id = self.located(INPUT, i);
                self.inputs.push(id);
            }
            self.position = self.built_in(self.vec4, 0);
            // Points without a size have none in Vulkan.
            self.point_size = self.built_in(self.float, 1);
        } else {
            self.color = self.located(OUTPUT, 0);
        }
    }

    fn uniform_block(&mut self, program: &Program) {
        let slots = program.instructions.iter()
            .filter_map(|i| if let Inst::LoadUniform(_, slot) = i { Some(slot + 1) } else { None })
            .max();
        let Some(slots) = slots else { return };
        let length = self.int_constant(slots);
        let array = self.global(TYPE_ARRAY, &[self.vec4, length]);
        self.decorate(array, &[6, 16]);
        let block = self.global(TYPE_STRUCT, &[array]);
        self.decorate(block, &[2]);
        put(&mut self.decorations, MEMBER_DECORATE, &[block, 0, 35, 0]);
        self.uniforms = self.variable(block, UNIFORM);
        self.decorate(self.uniforms, &[34, 0]);
        self.decorate(self.uniforms, &[33, 0]);
        self.uniform_at = self.global(TYPE_POINTER, &[UNIFORM, self.vec4]);
    }

    fn sampler_variables(&mut self, program: &Program) {
        if self.is_vertex {
            return;
        }
        for inst in &program.instructions {
            let Inst::TexSample(_, reg, _) = *inst else { continue };
            if self.samplers.len() == SAMPLERS || self.samplers.iter().any(|(r, _, _)| *r == reg) {
                continue;
            }
            let array = program.arrays.contains(&reg);
            let shape = array as usize;
            if self.image[shape] == 0 {
                let image = self.global(TYPE_IMAGE, &[self.float, 1, 0, array as u32, 0, 1, 0]);
                self.image[shape] = self.global(TYPE_SAMPLED_IMAGE, &[image]);
            }
            let id = self.variable(self.image[shape], UNIFORM_CONSTANT);
            self.decorate(id, &[34, 1]);
            self.decorate(id, &[33, self.samplers.len() as u32]);
            self.samplers.push((reg, id, array));
        }
    }

    fn int_constant(&mut self, value: u32) -> u32 {
        if let Some((_, id)) = self.ints.iter().find(|(v, _)| *v == value) {
            return *id;
        }
        let id = self.typed(CONSTANT, self.int, &[value]);
        self.ints.push((value, id));
        id
    }

    fn float_constant(&mut self, value: f32) -> u32 {
        let bits = value.to_bits();
        if let Some((_, id)) = self.floats.iter().find(|(v, _)| *v == bits) {
            return *id;
        }
        let id = self.typed(CONSTANT, self.float, &[bits]);
        self.floats.push((bits, id));
        id
    }

    fn vector_constant(&mut self, value: [f32; 4]) -> u32 {
        let bits = value.map(f32::to_bits);
        if let Some((_, id)) = self.vectors.iter().find(|(v, _)| *v == bits) {
            return *id;
        }
        let parts = value.map(|v| self.float_constant(v));
        let id = self.typed(CONSTANT_COMPOSITE, self.vec4, &parts);
        self.vectors.push((bits, id));
        id
    }

    /// An instruction of the function with a result.
    fn op(&mut self, op: u32, kind: u32, args: &[u32]) -> u32 {
        let id = self.id();
        self.code.extend_from_slice(&[(args.len() as u32 + 3) << 16 | op, kind, id]);
        self.code.extend_from_slice(args);
        id
    }

    fn ext(&mut self, function: u32, args: &[u32]) -> u32 {
        let mut all = vec![self.glsl, function];
        all.extend_from_slice(args);
        self.op(EXT_INST, self.vec4, &all)
    }

    fn label(&mut self, id: u32) {
        put(&mut self.code, LABEL, &[id]);
    }

    fn place(&mut self, reg: Reg) -> u32 {
        let at = reg as usize;
        if at >= self.regs.len() {
            self.regs.resize(at + 1, 0);
        }
        if self.regs[at] == 0 {
            let id = self.id();
            self.locals.extend_from_slice(&[5 << 16 | VARIABLE, self.local_at, id, LOCAL, self.zero]);
            self.regs[at] = id;
        }
        self.regs[at]
    }

    fn get(&mut self, reg: Reg) -> u32 {
        let at = self.place(reg);
        self.op(LOAD, self.vec4, &[at])
    }

    fn set(&mut self, reg: Reg, value: u32) {
        let at = self.place(reg);
        put(&mut self.code, STORE, &[at, value]);
    }

    fn lane(&mut self, vector: u32, lane: u32) -> u32 {
        self.op(COMPOSITE_EXTRACT, self.float, &[vector, lane])
    }

    /// The same number in all four places.
    fn spread(&mut self, number: u32) -> u32 {
        self.op(COMPOSITE_CONSTRUCT, self.vec4, &[number; 4])
    }

    /// `count` first components of both as a product, in all four places.
    fn dot(&mut self, a: u32, b: u32, count: u32) -> u32 {
        let (mut a, mut b) = (a, b);
        if count == 3 {
            a = self.op(VECTOR_SHUFFLE, self.vec3, &[a, a, 0, 1, 2]);
            b = self.op(VECTOR_SHUFFLE, self.vec3, &[b, b, 0, 1, 2]);
        }
        let product = self.op(DOT, self.float, &[a, b]);
        self.spread(product)
    }

    fn turned(&mut self, v: u32, order: [u32; 4]) -> u32 {
        self.op(VECTOR_SHUFFLE, self.vec4, &[v, v, order[0], order[1], order[2], order[3]])
    }

    /// 1 where the first lanes compare so, else 0.
    fn compare(&mut self, op: u32, a: Reg, b: Reg) -> u32 {
        let (a, b) = (self.get(a), self.get(b));
        let (a, b) = (self.lane(a, 0), self.lane(b, 0));
        let is = self.op(op, self.boolean, &[a, b]);
        let (one, none) = (self.float_constant(1.0), self.float_constant(0.0));
        let number = self.op(SELECT, self.float, &[is, one, none]);
        self.spread(number)
    }

    fn matrix(&mut self, matrix: Reg, vector: Reg, columns: u32) -> u32 {
        let vector = self.get(vector);
        let mut sum = 0;
        for i in 0..columns {
            let column = self.get(matrix + i);
            let factor = self.lane(vector, i);
            let part = self.op(VECTOR_TIMES_SCALAR, self.vec4, &[column, factor]);
            sum = if i == 0 { part } else { self.op(F_ADD, self.vec4, &[sum, part]) };
        }
        sum
    }

    /// The same order as the TGSI backend, with its blocks that are skipped
    /// as a whole and its shortcut for assignments that a block covers.
    fn body(&mut self, program: &Program) {
        if self.is_vertex {
            let one = self.float_constant(1.0);
            put(&mut self.code, STORE, &[self.point_size, one]);
        }
        let mut guards = program.guards.iter().filter(|g| g.start < g.end).peekable();
        let mut blocks: Vec<(usize, Reg, u32)> = vec![];
        for (pc, inst) in program.instructions.iter().enumerate() {
            while let Some((_, _, after)) = blocks.pop_if(|(end, _, _)| *end == pc) {
                self.leave(after);
            }
            while let Some(guard) = guards.next_if(|g| g.start == pc) {
                let after = self.begin_if(guard.condition);
                blocks.push((guard.end, guard.condition, after));
            }
            if let Inst::Select(dst, condition, value, old) = *inst {
                if dst == old && blocks.last().is_some_and(|b| b.1 == condition) {
                    self.inst(&Inst::Mov(dst, value));
                    continue;
                }
            }
            self.inst(inst);
        }
        while let Some((_, _, after)) = blocks.pop() {
            self.leave(after);
        }
    }

    fn begin_if(&mut self, reg: Reg) -> u32 {
        let condition = self.get(reg);
        let condition = self.lane(condition, 0);
        let none = self.float_constant(0.0);
        let is = self.op(F_NOT_EQUAL, self.boolean, &[condition, none]);
        let (inside, after) = (self.id(), self.id());
        put(&mut self.code, SELECTION_MERGE, &[after, 0]);
        put(&mut self.code, BRANCH_CONDITIONAL, &[is, inside, after]);
        self.label(inside);
        after
    }

    fn leave(&mut self, after: u32) {
        put(&mut self.code, BRANCH, &[after]);
        self.label(after);
    }

    fn inst(&mut self, inst: &Inst) {
        let v4 = self.vec4;
        let (to, value) = match *inst {
            Inst::LoadConst(d, v) => (d, self.vector_constant(v)),
            Inst::Mov(d, a) | Inst::IntToFloat(d, a) => (d, self.get(a)),
            Inst::Add(d, a, b) => (d, self.two(F_ADD, a, b)),
            Inst::Sub(d, a, b) => (d, self.two(F_SUB, a, b)),
            Inst::Mul(d, a, b) => (d, self.two(F_MUL, a, b)),
            Inst::Div(d, a, b) => (d, self.two(F_DIV, a, b)),
            Inst::Neg(d, a) => {
                let a = self.get(a);
                (d, self.op(F_NEGATE, v4, &[a]))
            }
            Inst::Dp3(d, a, b) => {
                let (a, b) = (self.get(a), self.get(b));
                (d, self.dot(a, b, 3))
            }
            Inst::Dp4(d, a, b) => {
                let (a, b) = (self.get(a), self.get(b));
                (d, self.dot(a, b, 4))
            }
            Inst::Cross(d, a, b) => {
                let (a, b) = (self.get(a), self.get(b));
                let (a1, b1) = (self.turned(a, [1, 2, 0, 3]), self.turned(b, [2, 0, 1, 3]));
                let (a2, b2) = (self.turned(a, [2, 0, 1, 3]), self.turned(b, [1, 2, 0, 3]));
                let (first, second) = (self.op(F_MUL, v4, &[a1, b1]), self.op(F_MUL, v4, &[a2, b2]));
                (d, self.op(F_SUB, v4, &[first, second]))
            }
            Inst::Normalize(d, a) => {
                let a = self.get(a);
                let square = self.dot(a, a, 3);
                let factor = self.ext(INVERSE_SQRT, &[square]);
                (d, self.op(F_MUL, v4, &[a, factor]))
            }
            Inst::Length(d, a) => {
                let a = self.get(a);
                let square = self.dot(a, a, 3);
                (d, self.ext(SQRT, &[square]))
            }
            Inst::Min(d, a, b) => (d, self.call(MIN, &[a, b])),
            Inst::Max(d, a, b) => (d, self.call(MAX, &[a, b])),
            Inst::Clamp(d, x, low, high) => {
                let (raised, high) = (self.call(MAX, &[x, low]), self.get(high));
                (d, self.ext(MIN, &[raised, high]))
            }
            Inst::Mix(d, a, b, t) => (d, self.call(MIX, &[a, b, t])),
            Inst::Abs(d, a) => (d, self.call(ABS, &[a])),
            Inst::Floor(d, a) => (d, self.call(FLOOR, &[a])),
            Inst::Fract(d, a) => (d, self.call(FRACT, &[a])),
            Inst::Pow(d, a, b) => (d, self.call(POW, &[a, b])),
            Inst::Sqrt(d, a) => (d, self.call(SQRT, &[a])),
            Inst::Rsqrt(d, a) => (d, self.call(INVERSE_SQRT, &[a])),
            Inst::Sin(d, a) => (d, self.call(SIN, &[a])),
            Inst::Cos(d, a) => (d, self.call(COS, &[a])),
            Inst::FloatToInt(d, a) => (d, self.call(TRUNC, &[a])),
            Inst::Reflect(d, i, n) => {
                let (i, n) = (self.get(i), self.get(n));
                let along = self.dot(n, i, 3);
                let twice = self.op(F_ADD, v4, &[along, along]);
                let part = self.op(F_MUL, v4, &[twice, n]);
                (d, self.op(F_SUB, v4, &[i, part]))
            }
            Inst::TexSample(d, sampler, at) => {
                let Some(&(_, id, array)) = self.samplers.iter().find(|(r, _, _)| *r == sampler) else {
                    // Only fragment shaders have textures, and eight of them.
                    let black = self.vector_constant([0.0, 0.0, 0.0, 1.0]);
                    return self.set(d, black);
                };
                let at = self.get(at);
                let (kind, lanes): (u32, &[u32]) = if array { (self.vec3, &[0, 1, 2]) } else { (self.vec2, &[0, 1]) };
                let mut args = vec![at, at];
                args.extend_from_slice(lanes);
                let at = self.op(VECTOR_SHUFFLE, kind, &args);
                let texture = self.op(LOAD, self.image[array as usize], &[id]);
                (d, self.op(SAMPLE_IMPLICIT, v4, &[texture, at]))
            }
            Inst::MatMul4(d, m, v) => (d, self.matrix(m, v, 4)),
            Inst::MatMul3(d, m, v) => (d, self.matrix(m, v, 3)),
            Inst::Swizzle(d, a, lanes, count) => {
                let lanes = if count == 1 { [lanes[0]; 4] } else { lanes };
                let a = self.get(a);
                (d, self.turned(a, lanes.map(u32::from)))
            }
            Inst::WriteMask(d, a, mask) => {
                let mask = if mask & 15 == 0 { 15 } else { mask };
                let (old, new) = (self.get(d), self.get(a));
                let from = |i: u32| if mask >> i & 1 != 0 { 4 + i } else { i };
                (d, self.op(VECTOR_SHUFFLE, v4, &[old, new, from(0), from(1), from(2), from(3)]))
            }
            Inst::CmpLt(d, a, b) => (d, self.compare(F_LESS, a, b)),
            Inst::CmpEq(d, a, b) => (d, self.compare(F_EQUAL, a, b)),
            Inst::Select(d, condition, a, b) => {
                let (condition, a, b) = (self.get(condition), self.get(a), self.get(b));
                let is = self.op(F_GREATER, self.bools, &[condition, self.zero]);
                (d, self.op(SELECT, v4, &[is, a, b]))
            }
            Inst::StorePosition(a) => {
                let a = self.get(a);
                let (z, w) = (self.lane(a, 2), self.lane(a, 3));
                let sum = self.op(F_ADD, self.float, &[z, w]);
                let half = self.float_constant(0.5);
                let depth = self.op(F_MUL, self.float, &[sum, half]);
                let a = self.op(COMPOSITE_INSERT, v4, &[depth, a, 2]);
                return put(&mut self.code, STORE, &[self.position, a]);
            }
            Inst::StoreFragColor(a) => {
                let a = self.get(a);
                return put(&mut self.code, STORE, &[self.color, a]);
            }
            Inst::StorePointSize(a) => {
                let a = self.get(a);
                let size = self.lane(a, 0);
                return put(&mut self.code, STORE, &[self.point_size, size]);
            }
            Inst::StoreVarying(i, a) => {
                let Some(&to) = self.varyings.get(i as usize).filter(|_| self.is_vertex) else { return };
                let a = self.get(a);
                return put(&mut self.code, STORE, &[to, a]);
            }
            Inst::LoadVarying(d, i) => {
                let Some(&from) = self.varyings.get(i as usize).filter(|_| !self.is_vertex) else { return };
                (d, self.op(LOAD, v4, &[from]))
            }
            Inst::LoadAttribute(d, i) => {
                let Some(&from) = self.inputs.get(i as usize) else { return };
                (d, self.op(LOAD, v4, &[from]))
            }
            Inst::LoadUniform(d, slot) => {
                let (first, slot) = (self.int_constant(0), self.int_constant(slot));
                let at = self.op(ACCESS_CHAIN, self.uniform_at, &[self.uniforms, first, slot]);
                (d, self.op(LOAD, v4, &[at]))
            }
            Inst::DiscardIf(condition) => {
                let after = self.begin_if(condition);
                put(&mut self.code, KILL, &[]);
                return self.label(after);
            }
            Inst::Discard => {
                // Nothing reaches the rest, but it needs a block of its own.
                put(&mut self.code, KILL, &[]);
                let rest = self.id();
                return self.label(rest);
            }
        };
        self.set(to, value);
    }

    fn two(&mut self, op: u32, a: Reg, b: Reg) -> u32 {
        let (a, b) = (self.get(a), self.get(b));
        self.op(op, self.vec4, &[a, b])
    }

    fn call(&mut self, function: u32, regs: &[Reg]) -> u32 {
        let args: Vec<u32> = regs.iter().map(|r| self.get(*r)).collect();
        self.ext(function, &args)
    }

    fn finish(mut self) -> Vec<u32> {
        let kind = self.global(TYPE_FUNCTION, &[self.void]);
        let start = self.id();
        let mut out = vec![0x0723_0203, 0x0001_0000, 0, self.next, 0];
        put(&mut out, CAPABILITY, &[1]);
        // "GLSL.std.450" and "main", with the zero at the end.
        put(&mut out, EXT_INST_IMPORT, &[self.glsl, 0x4c53_4c47, 0x6474_732e, 0x3035_342e, 0]);
        put(&mut out, MEMORY_MODEL, &[0, 1]);
        let mut entry = vec![if self.is_vertex { 0 } else { 4 }, self.main, 0x6e69_616d, 0];
        entry.extend_from_slice(&self.interface);
        put(&mut out, ENTRY_POINT, &entry);
        if !self.is_vertex {
            put(&mut out, EXECUTION_MODE, &[self.main, 7]);
        }
        out.extend_from_slice(&self.decorations);
        out.extend_from_slice(&self.globals);
        put(&mut out, FUNCTION, &[self.void, self.main, 0, kind]);
        put(&mut out, LABEL, &[start]);
        out.extend_from_slice(&self.locals);
        out.extend_from_slice(&self.code);
        put(&mut out, RETURN, &[]);
        put(&mut out, FUNCTION_END, &[]);
        out
    }
}
