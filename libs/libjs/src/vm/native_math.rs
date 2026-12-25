//! Math object methods + no_std math utility functions.

use super::Vm;
use crate::value::JsValue;

// ═══════════════════════════════════════════════════════════
// Math object native methods
// ═══════════════════════════════════════════════════════════

pub fn math_abs(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let n = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    JsValue::Number(n.abs())
}

pub fn math_floor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match arg_num(vm, args, 0) {
        Some(n) => JsValue::Number(floor_f64(n)),
        None => JsValue::Undefined,
    }
}

pub fn math_ceil(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match arg_num(vm, args, 0) {
        Some(n) => JsValue::Number(ceil_f64(n)),
        None => JsValue::Undefined,
    }
}

pub fn math_round(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let n = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if n.is_nan() || n.is_infinite() {
        return JsValue::Number(n);
    }
    // Preserve -0
    if n == 0.0 {
        return JsValue::Number(n);
    }
    // Per spec: for n in [-0.5, 0), return -0 (ties go to +∞, so -0.5 rounds to -0 too)
    if n >= -0.5 && n < 0.0 {
        return JsValue::Number(-0.0_f64);
    }
    JsValue::Number(floor_f64(n + 0.5))
}

pub fn math_trunc(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match arg_num(vm, args, 0) {
        Some(n) => JsValue::Number(trunc_f64(n)),
        None => JsValue::Undefined,
    }
}

/// None unless all of them are numbers. Zero is larger than negative zero.
pub(super) fn largest(args: &[JsValue]) -> Option<f64> {
    args.iter().try_fold(f64::NEG_INFINITY, |most, value| match *value {
        JsValue::Number(n) if most.is_nan() || n.is_nan() => Some(f64::NAN),
        JsValue::Number(n) if n > most || (n == most && most.is_sign_negative()) => Some(n),
        JsValue::Number(_) => Some(most),
        _ => None,
    })
}

pub(super) fn smallest(args: &[JsValue]) -> Option<f64> {
    args.iter().try_fold(f64::INFINITY, |least, value| match *value {
        JsValue::Number(n) if least.is_nan() || n.is_nan() => Some(f64::NAN),
        JsValue::Number(n) if n < least || (n == least && n.is_sign_negative()) => Some(n),
        JsValue::Number(_) => Some(least),
        _ => None,
    })
}

pub fn math_max(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(known) = largest(args) {
        return JsValue::Number(known);
    }
    let mut max = f64::NEG_INFINITY;
    for a in args {
        let n = crate::vm::native_array::to_number_vm(vm, a);
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if n.is_nan() {
            return JsValue::Number(f64::NAN);
        }
        if n > max {
            max = n;
        }
    }
    JsValue::Number(max)
}

pub fn math_min(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(known) = smallest(args) {
        return JsValue::Number(known);
    }
    let mut min = f64::INFINITY;
    for a in args {
        let n = crate::vm::native_array::to_number_vm(vm, a);
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if n.is_nan() {
            return JsValue::Number(f64::NAN);
        }
        if n < min {
            min = n;
        }
    }
    JsValue::Number(min)
}

pub fn math_pow(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let a = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    let b = match arg_num(vm, args, 1) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    JsValue::Number(pow_f64(a, b))
}

pub fn math_sqrt(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match arg_num(vm, args, 0) {
        Some(n) => JsValue::Number(sqrt_f64(n)),
        None => JsValue::Undefined,
    }
}

pub fn math_cbrt(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let n = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if n == 0.0 || n.is_nan() || n.is_infinite() {
        return JsValue::Number(n);
    }
    let sign = if n < 0.0 { -1.0 } else { 1.0 };
    JsValue::Number(sign * pow_f64(n * sign, 1.0 / 3.0))
}

pub fn math_sign(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let n = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if n.is_nan() {
        JsValue::Number(f64::NAN)
    } else if n > 0.0 {
        JsValue::Number(1.0)
    } else if n < 0.0 {
        JsValue::Number(-1.0)
    } else {
        JsValue::Number(0.0)
    }
}

pub fn math_log_fn(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match arg_num(vm, args, 0) {
        Some(n) => JsValue::Number(ln_approx(n)),
        None => JsValue::Undefined,
    }
}

pub fn math_log2(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let n = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    // Exact result for exact powers of 2 using IEEE 754 exponent extraction
    if n > 0.0 && n.is_finite() {
        let bits = n.to_bits();
        let mantissa = bits & 0x000F_FFFF_FFFF_FFFF;
        if mantissa == 0 {
            let exp = ((bits >> 52) & 0x7FF) as i32 - 1023;
            return JsValue::Number(exp as f64);
        }
    }
    JsValue::Number(ln_approx(n) / core::f64::consts::LN_2)
}

pub fn math_log10(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let n = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    // Exact result for exact powers of 10
    if n > 0.0 && n.is_finite() {
        let mut check = 1.0_f64;
        for exp in 0i32..=308 {
            if check == n {
                return JsValue::Number(exp as f64);
            }
            if check > n {
                break;
            }
            check *= 10.0;
        }
        let mut check = 0.1_f64;
        for exp in 1i32..=323 {
            if check == n {
                return JsValue::Number(-(exp as f64));
            }
            if check < n {
                break;
            }
            check /= 10.0;
        }
    }
    JsValue::Number(ln_approx(n) / core::f64::consts::LN_10)
}

pub fn math_sin(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match arg_num(vm, args, 0) {
        Some(n) => JsValue::Number(sin_approx(n)),
        None => JsValue::Undefined,
    }
}

pub fn math_cos(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match arg_num(vm, args, 0) {
        Some(n) => JsValue::Number(cos_approx(n)),
        None => JsValue::Undefined,
    }
}

pub fn math_tan(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let x = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    let c = cos_approx(x);
    if c == 0.0 {
        JsValue::Number(f64::INFINITY)
    } else {
        JsValue::Number(sin_approx(x) / c)
    }
}

pub fn math_atan2(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let y = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    let x = match arg_num(vm, args, 1) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    JsValue::Number(atan2_approx(y, x))
}

pub fn math_hypot(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // Per ES §21.3.2.18 step 1–2: coerce ALL arguments to Number first,
    // before inspecting any of them. Short-circuiting on Infinity before
    // running the remaining ToNumber calls would skip side effects from
    // their valueOf/Symbol.toPrimitive methods.
    let mut coerced: alloc::vec::Vec<f64> = alloc::vec::Vec::with_capacity(args.len());
    for a in args {
        let n = crate::vm::native_array::to_number_vm(vm, a);
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        coerced.push(n);
    }

    let mut has_nan = false;
    let mut sum = 0.0f64;
    for n in coerced {
        if n.is_infinite() {
            return JsValue::Number(f64::INFINITY);
        }
        if n.is_nan() {
            has_nan = true;
        } else {
            sum += n * n;
        }
    }
    if has_nan {
        return JsValue::Number(f64::NAN);
    }
    JsValue::Number(sqrt_f64(sum))
}

pub fn math_clz32(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // ToUint32: NaN, ±0, ±Infinity all become 0 → 32 leading zeros
    let n = match arg_num(vm, args, 0) {
        Some(n) => to_uint32(n),
        None => return JsValue::Undefined,
    };
    JsValue::Number(if n == 0 {
        32.0
    } else {
        n.leading_zeros() as f64
    })
}

pub fn math_fround(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match arg_num(vm, args, 0) {
        Some(n) => JsValue::Number(n as f32 as f64),
        None => JsValue::Undefined,
    }
}

pub fn math_random(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let mut seed = vm.random_state;
    seed ^= seed << 13;
    seed ^= seed >> 7;
    seed ^= seed << 17;
    vm.random_state = seed;
    let val = (seed & 0x000FFFFFFFFFFFFF) as f64 / (0x0010000000000000u64 as f64);
    JsValue::Number(val)
}

pub fn math_exp(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match arg_num(vm, args, 0) {
        Some(n) => JsValue::Number(exp_approx(n)),
        None => JsValue::Undefined,
    }
}

pub fn math_expm1(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let x = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if x.is_nan() {
        return JsValue::Number(f64::NAN);
    }
    // Preserve -0: expm1(-0) = -0
    if x == 0.0 {
        return JsValue::Number(x);
    }
    if x.is_infinite() {
        return JsValue::Number(if x > 0.0 { f64::INFINITY } else { -1.0 });
    }
    // For small x use Taylor series for precision: x + x²/2! + x³/3! + ...
    if x.abs() < 1e-4 {
        let x2 = x * x;
        return JsValue::Number(x + x2 / 2.0 + x2 * x / 6.0 + x2 * x2 / 24.0);
    }
    JsValue::Number(exp_approx(x) - 1.0)
}

pub fn math_log1p(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let x = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if x.is_nan() {
        return JsValue::Number(f64::NAN);
    }
    if x < -1.0 {
        return JsValue::Number(f64::NAN);
    }
    if x == -1.0 {
        return JsValue::Number(f64::NEG_INFINITY);
    }
    if x.is_infinite() {
        return JsValue::Number(f64::INFINITY);
    }
    // For small x use Taylor series: x - x²/2 + x³/3 - x⁴/4 + ...
    if x.abs() < 1e-4 {
        let x2 = x * x;
        return JsValue::Number(x - x2 / 2.0 + x2 * x / 3.0 - x2 * x2 / 4.0);
    }
    JsValue::Number(ln_approx(1.0 + x))
}

pub fn math_asin(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let x = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if x.is_nan() || x.abs() > 1.0 {
        return JsValue::Number(f64::NAN);
    }
    if x == 1.0 {
        return JsValue::Number(core::f64::consts::FRAC_PI_2);
    }
    if x == -1.0 {
        return JsValue::Number(-core::f64::consts::FRAC_PI_2);
    }
    if x == 0.0 {
        return JsValue::Number(0.0);
    }
    JsValue::Number(atan_approx(x / sqrt_f64(1.0 - x * x)))
}

pub fn math_acos(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let x = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if x.is_nan() || x.abs() > 1.0 {
        return JsValue::Number(f64::NAN);
    }
    if x == 1.0 {
        return JsValue::Number(0.0);
    }
    if x == -1.0 {
        return JsValue::Number(core::f64::consts::PI);
    }
    JsValue::Number(core::f64::consts::FRAC_PI_2 - atan_approx(x / sqrt_f64(1.0 - x * x)))
}

pub fn math_atan(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let x = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if x.is_nan() {
        return JsValue::Number(f64::NAN);
    }
    if x.is_infinite() {
        return JsValue::Number(if x > 0.0 {
            core::f64::consts::FRAC_PI_2
        } else {
            -core::f64::consts::FRAC_PI_2
        });
    }
    JsValue::Number(atan_approx(x))
}

pub fn math_sinh(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let x = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if x.is_nan() {
        return JsValue::Number(f64::NAN);
    }
    // Preserve -0: sinh(-0) = -0
    if x == 0.0 {
        return JsValue::Number(x);
    }
    if x.is_infinite() {
        return JsValue::Number(x);
    }
    JsValue::Number((exp_approx(x) - exp_approx(-x)) / 2.0)
}

pub fn math_cosh(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let x = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if x.is_nan() {
        return JsValue::Number(f64::NAN);
    }
    if x.is_infinite() {
        return JsValue::Number(f64::INFINITY);
    }
    JsValue::Number((exp_approx(x) + exp_approx(-x)) / 2.0)
}

pub fn math_tanh(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let x = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if x.is_nan() {
        return JsValue::Number(f64::NAN);
    }
    if x.is_infinite() {
        return JsValue::Number(if x > 0.0 { 1.0 } else { -1.0 });
    }
    // Preserve -0: tanh(-0) = -0
    if x == 0.0 {
        return JsValue::Number(x);
    }
    let ex = exp_approx(x);
    let enx = exp_approx(-x);
    JsValue::Number((ex - enx) / (ex + enx))
}

pub fn math_acosh(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let x = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if x.is_nan() || x < 1.0 {
        return JsValue::Number(f64::NAN);
    }
    if x == 1.0 {
        return JsValue::Number(0.0);
    }
    if x.is_infinite() {
        return JsValue::Number(f64::INFINITY);
    }
    JsValue::Number(ln_approx(x + sqrt_f64(x * x - 1.0)))
}

pub fn math_asinh(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let x = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if x.is_nan() {
        return JsValue::Number(f64::NAN);
    }
    if x.is_infinite() {
        return JsValue::Number(x);
    }
    // Preserve -0: asinh(-0) = -0
    if x == 0.0 {
        return JsValue::Number(x);
    }
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let ax = x * sign;
    JsValue::Number(sign * ln_approx(ax + sqrt_f64(ax * ax + 1.0)))
}

pub fn math_atanh(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let x = match arg_num(vm, args, 0) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    if x.is_nan() || x.abs() > 1.0 {
        return JsValue::Number(f64::NAN);
    }
    if x == 1.0 {
        return JsValue::Number(f64::INFINITY);
    }
    if x == -1.0 {
        return JsValue::Number(f64::NEG_INFINITY);
    }
    // Preserve -0: atanh(-0) = -0
    if x == 0.0 {
        return JsValue::Number(x);
    }
    JsValue::Number(ln_approx((1.0 + x) / (1.0 - x)) / 2.0)
}

pub fn math_imul(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // Spec: ToUint32 each arg, then multiply modulo 2^32, then interpret as i32
    let a = match arg_num(vm, args, 0) {
        Some(n) => to_uint32(n) as i32,
        None => return JsValue::Undefined,
    };
    let b = match arg_num(vm, args, 1) {
        Some(n) => to_uint32(n) as i32,
        None => return JsValue::Undefined,
    };
    JsValue::Number(a.wrapping_mul(b) as f64)
}

// ═══════════════════════════════════════════════════════════
// no_std math utilities
// ═══════════════════════════════════════════════════════════

fn arg_num(vm: &mut Vm, args: &[JsValue], i: usize) -> Option<f64> {
    match args.get(i) {
        Some(v) => {
            let n = crate::vm::native_array::to_number_vm(vm, v);
            if vm.pending_exception.is_some() {
                None
            } else {
                Some(n)
            }
        }
        None => Some(f64::NAN),
    }
}

/// Safe i64 range for float-to-integer conversions (beyond this all floats are already integers).
const I64_MAX_F64: f64 = 9.2233720368547758e18_f64;

pub fn floor_f64(n: f64) -> f64 {
    if n.is_nan() || n.is_infinite() {
        return n;
    }
    // Preserve -0
    if n == 0.0 {
        return n;
    }
    // Beyond i64 range all floats are exact integers already
    if n >= I64_MAX_F64 || n <= -I64_MAX_F64 {
        return n;
    }
    let i = n as i64;
    if (i as f64) <= n {
        i as f64
    } else {
        (i - 1) as f64
    }
}

pub fn ceil_f64(n: f64) -> f64 {
    if n.is_nan() || n.is_infinite() {
        return n;
    }
    // Preserve -0
    if n == 0.0 {
        return n;
    }
    // For values in (-1, 0): ceil is -0 (same as -Math.floor(-x) rule)
    if n > -1.0 && n < 0.0 {
        return -0.0_f64;
    }
    // Beyond i64 range all floats are exact integers already
    if n >= I64_MAX_F64 || n <= -I64_MAX_F64 {
        return n;
    }
    let i = n as i64;
    if (i as f64) >= n {
        i as f64
    } else {
        (i + 1) as f64
    }
}

pub fn trunc_f64(n: f64) -> f64 {
    if n.is_nan() || n.is_infinite() {
        return n;
    }
    // Preserve -0
    if n == 0.0 {
        return n;
    }
    // Values in (-1, 0): trunc toward zero gives -0 (matching Math.ceil for negatives)
    if n > -1.0 && n < 0.0 {
        return -0.0_f64;
    }
    // Beyond i64 range all floats are exact integers already
    if n >= I64_MAX_F64 || n <= -I64_MAX_F64 {
        return n;
    }
    n as i64 as f64
}

pub fn sqrt_f64(n: f64) -> f64 {
    if n.is_nan() || n < 0.0 {
        return f64::NAN;
    }
    if n == 0.0 {
        return n;
    } // preserve -0 if ever passed
    if n.is_infinite() {
        return f64::INFINITY;
    }
    if n == 1.0 {
        return 1.0;
    }
    #[cfg(target_arch = "x86_64")]
    {
        // SSE2 is a baseline feature on x86-64. SQRTSD rounds once and
        // handles subnormals without an iterative approximation.
        unsafe {
            use core::arch::x86_64::{_mm_cvtsd_f64, _mm_set_sd, _mm_sqrt_sd};
            let v = _mm_set_sd(n);
            _mm_cvtsd_f64(_mm_sqrt_sd(v, v))
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        // Use IEEE 754 bit trick for initial estimate, then Newton-Raphson
        let bits = n.to_bits();
        let exp = (bits >> 52) as i64 - 1023;
        // Initial estimate: 2^(exp/2), accurate to ~50%
        let init_exp = ((exp / 2) + 1023) as u64;
        let mut x = f64::from_bits(init_exp << 52);
        // Newton-Raphson: converges quadratically, ~7 iterations for full f64 precision
        for _ in 0..8 {
            let next = (x + n / x) * 0.5;
            if next == x {
                break;
            }
            x = next;
        }
        x
    }
}

pub fn pow_f64(base: f64, exp: f64) -> f64 {
    // ECMAScript spec section 21.3.2.26 / applying-the-exp-operator rules:

    // If exp is ±0, result is always 1 (even for NaN base)
    if exp == 0.0 {
        return 1.0;
    }
    // If exp is NaN, result is NaN
    if exp.is_nan() {
        return f64::NAN;
    }
    // If base is NaN, result is NaN
    if base.is_nan() {
        return f64::NAN;
    }

    let abs_base = base.abs();

    // Infinite exponent rules
    if exp.is_infinite() {
        // |base| == 1 with infinite exp → NaN
        if abs_base == 1.0 {
            return f64::NAN;
        }
        if exp > 0.0 {
            return if abs_base > 1.0 { f64::INFINITY } else { 0.0 };
        } else {
            return if abs_base > 1.0 { 0.0 } else { f64::INFINITY };
        }
    }

    // Infinite base rules
    if base.is_infinite() {
        if base > 0.0 {
            // +Infinity
            return if exp > 0.0 { f64::INFINITY } else { 0.0 };
        } else {
            // -Infinity
            let odd = is_odd_integer(exp);
            if exp > 0.0 {
                return if odd {
                    f64::NEG_INFINITY
                } else {
                    f64::INFINITY
                };
            } else {
                return if odd { -0.0_f64 } else { 0.0 };
            }
        }
    }

    // Zero base rules (including -0)
    if base == 0.0 {
        let neg_base = base.is_sign_negative();
        let odd = is_odd_integer(exp);
        if exp > 0.0 {
            return if neg_base && odd { -0.0_f64 } else { 0.0 };
        } else {
            // exp < 0
            return if neg_base && odd {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            };
        }
    }

    // Negative base with non-integer exponent → NaN
    if base < 0.0 {
        if !is_integer_finite(exp) {
            return f64::NAN;
        }
        let abs_result = pow_positive(-base, exp.abs());
        let negate = is_odd_integer(exp);
        let result = if negate { -abs_result } else { abs_result };
        return if exp < 0.0 { 1.0 / result } else { result };
    }

    // Normal positive base
    pow_positive(base, exp)
}

fn is_integer_finite(n: f64) -> bool {
    n.is_finite() && n == floor_f64(n)
}

fn is_odd_integer(n: f64) -> bool {
    is_integer_finite(n) && {
        // n % 2 != 0 but safe for large values
        let half = n / 2.0;
        half != floor_f64(half)
    }
}

fn pow_positive(base: f64, exp: f64) -> f64 {
    if exp == 0.5 {
        return sqrt_f64(base);
    }
    // Integer exponent fast path (for small exponents)
    if exp == floor_f64(exp) && exp.abs() < 1000.0 {
        let n = exp as i64;
        if n >= 0 {
            let mut r = 1.0_f64;
            for _ in 0..n {
                r *= base;
            }
            r
        } else {
            let mut r = 1.0_f64;
            for _ in 0..(-n) {
                r *= base;
            }
            1.0 / r
        }
    } else {
        exp_approx(exp * ln_approx(base))
    }
}

pub fn ln_approx(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x.is_infinite() {
        return f64::INFINITY;
    }
    let mut val = x;
    let mut e: f64 = 0.0;
    while val > 2.0 {
        val /= 2.0;
        e += 1.0;
    }
    while val < 0.5 {
        val *= 2.0;
        e -= 1.0;
    }
    let t = (val - 1.0) / (val + 1.0);
    let t2 = t * t;
    let mut sum = t;
    let mut term = t;
    for i in 0..20 {
        term *= t2;
        sum += term / (2 * i + 3) as f64;
    }
    2.0 * sum + e * core::f64::consts::LN_2
}

pub fn exp_approx(x: f64) -> f64 {
    if x > 709.0 {
        return f64::INFINITY;
    }
    if x < -709.0 {
        return 0.0;
    }
    let ratio = x / core::f64::consts::LN_2;
    let k = floor_f64(ratio + 0.5) as i32;
    let r = x - k as f64 * core::f64::consts::LN_2;
    let mut sum = 1.0;
    let mut term = 1.0;
    for i in 1..30 {
        term *= r / i as f64;
        sum += term;
        if term.abs() < 1e-15 {
            break;
        }
    }
    let mut result = sum;
    if k >= 0 {
        for _ in 0..k.min(1023) {
            result *= 2.0;
        }
    } else {
        for _ in 0..(-k).min(1023) {
            result /= 2.0;
        }
    }
    result
}

/// The quarter of the circle `x` lies in and the angle left, at most an
/// eighth of a circle. Pi/2 is subtracted in three parts, so the angle stays
/// exact far beyond the first turns.
fn quarter(x: f64) -> (i64, f64) {
    const HIGH: f64 = 1.57079632673412561417e+00;
    const MIDDLE: f64 = 6.07710050630396597660e-11;
    const LOW: f64 = 2.02226624879595063154e-21;
    let x = if x.abs() < 1e9 { x } else { x % (2.0 * core::f64::consts::PI) };
    let turns = floor_f64(x * core::f64::consts::FRAC_2_PI + 0.5);
    ((turns as i64) & 3, ((x - turns * HIGH) - turns * MIDDLE) - turns * LOW)
}

/// Sum of the Taylor series that starts with `term` at the power `from`.
fn series(angle: f64, mut term: f64, from: u32) -> f64 {
    let square = angle * angle;
    let mut rest = 0.0;
    let mut power = from as f64;
    for _ in 0..9 {
        term *= -square / ((power + 1.0) * (power + 2.0));
        rest += term;
        power += 2.0;
    }
    rest
}

fn sin_approx(x: f64) -> f64 {
    if x.is_nan() || x.is_infinite() {
        return f64::NAN;
    }
    let (turns, angle) = quarter(x);
    turned(turns, angle, x)
}

fn turned(turns: i64, angle: f64, whole: f64) -> f64 {
    match turns & 3 {
        // Keeps the sign of zero.
        0 if angle == 0.0 && whole == 0.0 => whole,
        0 => angle + series(angle, angle, 1),
        1 => 1.0 + series(angle, 1.0, 0),
        2 => -(angle + series(angle, angle, 1)),
        _ => -(1.0 + series(angle, 1.0, 0)),
    }
}

fn cos_approx(x: f64) -> f64 {
    if x.is_nan() || x.is_infinite() {
        return f64::NAN;
    }
    let (turns, angle) = quarter(x);
    turned(turns + 1, angle, 1.0)
}

fn atan2_approx(y: f64, x: f64) -> f64 {
    // NaN in either arg → NaN
    if y.is_nan() || x.is_nan() {
        return f64::NAN;
    }
    let pi = core::f64::consts::PI;
    // Handle infinities per spec
    if y.is_infinite() && x.is_infinite() {
        return if y > 0.0 {
            if x > 0.0 {
                pi / 4.0
            } else {
                3.0 * pi / 4.0
            }
        } else {
            if x > 0.0 {
                -pi / 4.0
            } else {
                -3.0 * pi / 4.0
            }
        };
    }
    if x.is_infinite() {
        return if x > 0.0 {
            if y.is_sign_negative() {
                -0.0_f64
            } else {
                0.0
            }
        } else {
            if y < 0.0 {
                -pi
            } else {
                pi
            }
        };
    }
    if y.is_infinite() {
        return if y > 0.0 { pi / 2.0 } else { -pi / 2.0 };
    }
    if x == 0.0 {
        if y == 0.0 {
            return if x.is_sign_negative() {
                if y.is_sign_negative() {
                    -pi
                } else {
                    pi
                }
            } else {
                if y.is_sign_negative() {
                    -0.0_f64
                } else {
                    0.0
                }
            };
        }
        return if y > 0.0 { pi / 2.0 } else { -pi / 2.0 };
    }
    let a = atan_approx(y / x);
    if x > 0.0 {
        a
    } else if y >= 0.0 {
        a + pi
    } else {
        a - pi
    }
}

fn atan_approx(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    let pi_2 = core::f64::consts::FRAC_PI_2;
    if x.abs() > 1.0 {
        let sign = if x > 0.0 { 1.0 } else { -1.0 };
        return sign * pi_2 - atan_approx(1.0 / x);
    }
    // The series converges slowly near one, so turn by an eighth of a circle.
    if x.abs() > 0.42 {
        let sign = if x > 0.0 { 1.0 } else { -1.0 };
        return sign * (core::f64::consts::FRAC_PI_4 + atan_approx((x.abs() - 1.0) / (x.abs() + 1.0)));
    }
    let mut sum = x;
    let mut term = x;
    let x2 = x * x;
    for i in 1..25 {
        term *= -x2;
        sum += term / (2 * i + 1) as f64;
    }
    sum
}

/// Convert f64 to u32 following ECMAScript ToUint32 semantics.
/// NaN, ±0, ±Infinity all map to 0.
pub fn to_uint32(n: f64) -> u32 {
    if !n.is_finite() || n == 0.0 {
        return 0;
    }
    // Truncate to integer, then take modulo 2^32
    if n.abs() < 9_223_372_036_854_775_808.0 {
        return n as i64 as u32;
    }
    (n % 4_294_967_296.0) as i64 as u32
}
