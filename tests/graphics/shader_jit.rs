//! The compiler of shaders for the processor against the interpreter: random
//! programs with nested branches have to leave the same values in every register.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libgl/src/compiler/backend_jit.rs"]
mod backend_jit;
#[path = "../../libs/libgl/src/compiler/backend_sw.rs"]
mod backend_sw;
#[path = "../../libs/libgl/src/compiler/ir.rs"]
mod ir;
#[path = "../../libs/libgl/src/rasterizer/math.rs"]
pub mod math;
#[path = "../../libs/libgl/src/simd.rs"]
mod simd;
mod compiler {
    pub(crate) use crate::backend_sw;
}
mod rasterizer {
    pub const MAX_VARYINGS: usize = 8;
    pub use super::math;
}

use ir::{Guard, Inst, Program};

// Exercise the production code's mapping lifetime. Keep fault injection local
// to each test thread so the random programs can run at the same time.
mod syscall {
    use std::cell::Cell;

    extern "C" {
        #[link_name = "mmap"]
        fn map(at: *mut u8, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut u8;
        fn mprotect(at: *mut u8, len: usize, prot: i32) -> i32;
        #[link_name = "munmap"]
        fn unmap(at: *mut u8, len: usize) -> i32;
    }

    const READ: i32 = 1;
    const WRITE: i32 = 2;
    const EXEC: i32 = 4;
    const PRIVATE_ANONYMOUS: i32 = 0x22;
    thread_local! {
        pub static FAIL_MAP: Cell<bool> = const { Cell::new(false) };
        pub static FAIL_PROTECT: Cell<bool> = const { Cell::new(false) };
        pub static ACTIVE: Cell<Option<(u64, u32)>> = const { Cell::new(None) };
    }

    pub fn mmap(size: u32) -> u64 {
        if FAIL_MAP.replace(false) {
            return u64::MAX;
        }
        let addr = unsafe {
            map(core::ptr::null_mut(), size as usize, READ | WRITE, PRIVATE_ANONYMOUS, -1, 0)
        } as u64;
        assert_ne!(addr, u64::MAX);
        assert_eq!(ACTIVE.replace(Some((addr, size))), None);
        addr
    }

    pub fn protect_code(addr: u64, size: u32) -> bool {
        assert_eq!(ACTIVE.get(), Some((addr, size)));
        !FAIL_PROTECT.replace(false)
            && unsafe { mprotect(addr as *mut u8, size as usize, READ | EXEC) == 0 }
    }

    pub fn munmap(addr: u64, size: u32) -> u64 {
        assert_eq!(ACTIVE.take(), Some((addr, size)));
        assert_eq!(unsafe { unmap(addr as *mut u8, size as usize) }, 0);
        0
    }
}

type Regs = Box<[[f32; 4]; ir::MAX_REGS]>;

fn sample(unit: u32, u: f32, v: f32) -> [f32; 4] {
    // Uses the processor registers itself, as every function may.
    [u.sin() + unit as f32, v.cos(), (u * v).abs().sqrt(), u - v]
}

fn program(instructions: Vec<Inst>, guards: Vec<Guard>, num_regs: u32) -> Program {
    Program { instructions, guards, num_regs, attributes: vec![], varyings: vec![], uniforms: vec![], arrays: vec![], locals: vec![] }
}

/// All registers and the colour, from the compiled program and the interpreter.
fn both(p: &Program, start: &Regs) -> [(Regs, [f32; 4]); 2] {
    let uniforms = [[0.25, -3.0, 7.5, 1.0], [2.0, 0.0, -0.0, 0.5]];
    let varyings = [[0.1, 0.9, -1.5, 1.0], [4.0, 3.0, 2.0, 1.0]];
    let jit = backend_jit::compile_jit(p).expect("compiles");
    let mut regs = start.clone();
    let mut color = [0.0, 0.0, 0.0, 1.0];
    let mut context = backend_jit::JitContext {
        regs: regs.as_mut_ptr() as *mut f32,
        uniforms: uniforms.as_ptr() as *const f32,
        attributes: core::ptr::null(),
        varyings_in: varyings.as_ptr() as *const f32,
        varyings_out: core::ptr::null_mut(),
        position: core::ptr::null_mut(),
        frag_color: color.as_mut_ptr(),
        point_size: core::ptr::null_mut(),
        tex_sample: sample as usize,
        discarded: 0,
    };
    // SAFETY: the compiled program and its register storage outlive the call.
    unsafe { (jit.as_fn())(&mut context) };
    drop(jit);
    assert_eq!(syscall::ACTIVE.get(), None);
    let mut exec = backend_sw::ShaderExec::new(p.num_regs, 2);
    exec.regs = **start;
    exec.execute(p, &[], &uniforms, Some(&varyings), sample);
    assert_eq!(context.discarded != 0, exec.discarded);
    [(regs, color), (Box::new(exec.regs), exec.frag_color)]
}

/// The strength of a highlight, with bases just below 1 as on a flat surface.
#[test]
fn powers_match_the_host_on_both_ways() {
    let mut start: Regs = Box::new([[0.0; 4]; ir::MAX_REGS]);
    start[1] = [0.95, 0.99, 0.999, 1.5];
    start[2] = [36.0, 36.0, 36.0, 2.2];
    let p = program(vec![Inst::Pow(0, 1, 2), Inst::StoreFragColor(0)], vec![], 3);
    for (_, color) in both(&p, &start) {
        for i in 0..4 {
            let want = start[1][i].powf(start[2][i]);
            assert!((color[i] - want).abs() <= 1e-4 * want, "{color:?}, not {want} at {i}");
        }
    }
}

#[test]
fn large_programs_run_to_the_last_instruction() {
    let mut start: Regs = Box::new([[0.0; 4]; ir::MAX_REGS]);
    start[1] = [1.0; 4];
    for (count, minimum) in [(400, 4096), (5000, 47 * 1024)] {
        let mut code = vec![Inst::Add(0, 0, 1); count];
        code.push(Inst::StoreFragColor(0));
        let p = program(code, vec![], 2);
        let jit = backend_jit::compile_jit(&p).expect("large shader");
        assert!(jit.code_len() > minimum);
        let (addr, size) = syscall::ACTIVE.get().unwrap();
        assert_eq!(jit.as_fn() as usize as u64, addr);
        assert!(size as usize >= jit.code_len());
        drop(jit);
        assert_eq!(syscall::ACTIVE.get(), None);
        let [got, expected] = both(&p, &start);
        assert_eq!(got.1, [count as f32; 4]);
        assert_eq!(got, expected);
    }
}

#[test]
fn failed_mapping_or_protection_leaves_no_code() {
    let p = program(vec![Inst::StoreFragColor(0)], vec![], 1);
    for fault in [&syscall::FAIL_MAP, &syscall::FAIL_PROTECT] {
        fault.set(true);
        assert!(backend_jit::compile_jit(&p).is_none());
        assert!(!fault.get());
        assert_eq!(syscall::ACTIVE.get(), None);
    }
}

struct Dice(u32);

impl Dice {
    fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 % n
    }
    fn value(&mut self) -> f32 {
        match self.below(8) {
            0 => 0.0,
            1 => 1.0,
            _ => (self.below(20001) as f32 - 10000.0) * 0.0031,
        }
    }
}

/// Registers of a random program. More than the processor keeps.
const REGS: u32 = 24;
/// Three more: a texture, and the limits of all values. The interpreter rounds down only
/// within the range of whole numbers.
const LOW: u32 = REGS;
const HIGH: u32 = REGS + 1;
const UNIT: u32 = REGS + 2;

fn instruction(d: &mut Dice) -> Inst {
    let (t, a, b, c) = (d.below(REGS), d.below(REGS), d.below(REGS), d.below(REGS));
    match d.below(27) {
        0 => Inst::LoadConst(t, [d.value(), d.value(), d.value(), d.value()]),
        1 => Inst::Mov(t, a),
        2 => Inst::Add(t, a, b),
        3 => Inst::Sub(t, a, b),
        4 => Inst::Mul(t, a, b),
        5 => Inst::Div(t, a, b),
        6 => Inst::Neg(t, a),
        7 => Inst::Abs(t, a),
        8 => Inst::Min(t, a, b),
        9 => Inst::Max(t, a, b),
        10 => Inst::Clamp(t, a, b, c),
        11 => Inst::Mix(t, a, b, c),
        12 => Inst::Floor(t, a),
        13 => Inst::Fract(t, a),
        14 => Inst::Sin(t, a),
        15 => Inst::Cos(t, a),
        16 => Inst::TexSample(t, UNIT, b),
        17 | 18 => Inst::Swizzle(t, a, [0; 4].map(|_: u8| d.below(4) as u8), 1 + d.below(4) as u8),
        19 | 20 => Inst::WriteMask(t, a, d.below(16) as u8),
        21 => Inst::CmpLt(t, a, b),
        22 => Inst::CmpEq(t, a, b),
        23 => Inst::Select(t, a, b, c),
        24 => Inst::LoadUniform(t, d.below(2)),
        25 => Inst::LoadVarying(t, d.below(2)),
        _ => Inst::Cross(t, a, b),
    }
}

fn same(got: f32, want: f32) -> bool {
    got == want || got.is_nan() && want.is_nan()
}

#[test]
fn random_programs_leave_the_same_values_as_the_interpreter() {
    let mut d = Dice(0x5EED_1234);
    let mut skipped = 0;
    for round in 0..3000 {
        let mut code = Vec::new();
        for _ in 0..5 + d.below(60) {
            let next = instruction(&mut d);
            let grown = match next {
                Inst::Mul(t, ..) | Inst::Div(t, ..) | Inst::Mix(t, ..) | Inst::Cross(t, ..) => Some(t),
                _ => None,
            };
            code.push(next);
            code.extend(grown.map(|t| Inst::Clamp(t, t, LOW, HIGH)));
        }
        code.push(Inst::StoreFragColor(d.below(REGS)));
        // Two branches in a row, the second with another one inside.
        let mut at = [0; 6].map(|_: usize| d.below(code.len() as u32 + 1) as usize);
        at.sort();
        let mut guard = |start, end| Guard { condition: d.below(REGS), start, end };
        let guards = vec![guard(at[0], at[1]), guard(at[2], at[5]), guard(at[3], at[4])];
        let mut start: Regs = Box::new([[0.0; 4]; ir::MAX_REGS]);
        for reg in start.iter_mut().take(REGS as usize) {
            *reg = [0; 4].map(|_: u8| d.value());
        }
        start[LOW as usize] = [-1000.0; 4];
        start[UNIT as usize] = [2.0; 4];
        start[HIGH as usize] = [1000.0; 4];
        skipped += guards.iter().filter(|g| start[g.condition as usize][0] == 0.0).count();
        let p = program(code, guards, REGS + 3);
        let [(regs, color), (want, wanted)] = both(&p, &start);
        for r in 0..REGS as usize {
            for lane in 0..4 {
                assert!(same(regs[r][lane], want[r][lane]), "round {round}, register {r}: {:?}, not {:?}\n{:#?}", regs[r], want[r], p);
            }
        }
        assert!((0..4).all(|i| same(color[i], wanted[i])), "round {round}: {color:?}, not {wanted:?}");
    }
    assert!(skipped > 100, "{skipped} branches were skipped");
}

/// These use an approximation, or add in another order.
#[test]
fn lengths_and_products_agree_closely() {
    let mut d = Dice(77);
    for _ in 0..500 {
        let mut start: Regs = Box::new([[0.0; 4]; ir::MAX_REGS]);
        for reg in start.iter_mut().take(16) {
            *reg = [0; 4].map(|_: u8| d.value() + 0.01);
        }
        let code = vec![
            Inst::Normalize(2, 0),
            Inst::Length(3, 0),
            Inst::Reflect(4, 0, 2),
            Inst::Dp3(5, 0, 1),
            Inst::Dp4(6, 0, 1),
            Inst::Abs(7, 0),
            Inst::Rsqrt(8, 7),
            Inst::Sqrt(9, 7),
            Inst::MatMul4(10, 12, 0),
            Inst::MatMul3(11, 12, 1),
        ];
        let [(got, _), (want, _)] = both(&program(code, vec![], 16), &start);
        for r in 2..12 {
            for lane in 0..4 {
                let (a, b) = (got[r][lane], want[r][lane]);
                assert!((a - b).abs() <= 0.01 * (1.0 + b.abs()) || start[0].contains(&0.0), "register {r}: {:?}, not {:?} from {:?}", got[r], want[r], start[0]);
            }
        }
    }
}

#[test]
fn conditional_discard_reads_only_the_first_lane() {
    let p = program(vec![Inst::DiscardIf(0), Inst::LoadConst(1, [1.0; 4])], vec![], 2);
    assert!(p.discards());
    for x in [0.0, -0.0, 1.0, -1.0] {
        let mut start = Box::new([[0.0; 4]; ir::MAX_REGS]);
        start[0] = [x, 1.0, 1.0, 1.0];
        for (regs, _) in both(&p, &start) {
            assert_eq!(regs[1], if x == 0.0 { [1.0; 4] } else { [0.0; 4] });
        }
    }
}
