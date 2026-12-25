//! Number.prototype methods.

use alloc::string::String;
use alloc::vec::Vec;

use super::native_math::trunc_f64;
use super::Vm;
use crate::value::*;

fn this_number_value(vm: &mut Vm) -> Option<f64> {
    match &vm.current_this {
        JsValue::Number(n) => Some(*n),
        JsValue::Object(obj) => {
            let o = obj.borrow();
            match o.primitive_value.as_deref() {
                Some(JsValue::Number(n)) => Some(*n),
                _ => {
                    let err = vm
                        .make_type_error("Number.prototype method called on incompatible receiver");
                    drop(o);
                    vm.throw_native(err);
                    None
                }
            }
        }
        _ => {
            let err = vm.make_type_error("Number.prototype method called on incompatible receiver");
            vm.throw_native(err);
            None
        }
    }
}

fn to_number_arg(vm: &mut Vm, value: &JsValue) -> Option<f64> {
    let n = crate::vm::native_array::to_number_vm(vm, value);
    if vm.pending_exception.is_some() {
        None
    } else {
        Some(n)
    }
}

// ═══════════════════════════════════════════════════════════
// Number.prototype methods
// ═══════════════════════════════════════════════════════════

pub fn number_to_locale_string(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(value) = this_number_value(vm) else { return JsValue::Undefined };
    super::native_intl::format_localized_number(vm, args, value)
}

pub fn number_to_string(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let n = match this_number_value(vm) {
        Some(n) => n,
        None => return JsValue::Undefined,
    };
    let radix = match args.first() {
        None | Some(JsValue::Undefined) => 10,
        Some(v) => {
            let r = match to_number_arg(vm, v) {
                Some(n) => n as u32,
                None => return JsValue::Undefined,
            };
            if r < 2 || r > 36 {
                let err = vm.make_range_error("toString() radix must be between 2 and 36");
                vm.throw_native(err);
                return JsValue::Undefined;
            }
            r
        }
    };

    if radix == 10 {
        return JsValue::String(format_number(n).into());
    }

    if n.is_nan() {
        return JsValue::String(String::from("NaN").into());
    }
    if n.is_infinite() {
        return JsValue::String(if n > 0.0 {
            String::from("Infinity").into()
        } else {
            String::from("-Infinity").into()
        });
    }

    JsValue::String(in_radix(n, radix as u32).into())
}

/// The shortest digits that tell the number from its neighbours, as in V8.
fn in_radix(number: f64, radix: u32) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    const WHOLE: f64 = 9007199254740992.0; // Greater numbers have no fraction.
    let value = number.abs();
    let base = f64::from(radix);
    let mut whole = if value < WHOLE { value as u64 as f64 } else { value };
    let mut fraction = value - whole;
    let mut after = Vec::new();
    let mut delta = (0.5 * (f64::from_bits(value.to_bits() + 1) - value)).max(f64::from_bits(1));
    if fraction >= delta {
        loop {
            fraction *= base;
            delta *= base;
            let digit = fraction as usize;
            after.push(digit);
            fraction -= digit as f64;
            if (fraction > 0.5 || fraction == 0.5 && digit % 2 == 1) && fraction + delta > 1.0 {
                // Round up. The carry may reach the whole part.
                loop {
                    match after.pop() {
                        None => {
                            whole += 1.0;
                            break;
                        }
                        Some(digit) if digit + 1 < radix as usize => {
                            after.push(digit + 1);
                            break;
                        }
                        Some(_) => {}
                    }
                }
                break;
            }
            if fraction < delta {
                break;
            }
        }
    }
    let mut before = Vec::new();
    while whole > WHOLE {
        whole /= base;
        before.push(b'0');
    }
    let mut rest = whole as u64;
    loop {
        before.push(DIGITS[(rest % u64::from(radix)) as usize]);
        rest /= u64::from(radix);
        if rest == 0 {
            break;
        }
    }
    let mut text = String::new();
    if number < 0.0 {
        text.push('-');
    }
    text.extend(before.iter().rev().map(|digit| *digit as char));
    if !after.is_empty() {
        text.push('.');
        text.extend(after.iter().map(|digit| DIGITS[*digit] as char));
    }
    text
}

pub fn number_value_of(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    match this_number_value(vm) {
        Some(n) => JsValue::Number(n),
        None => JsValue::Undefined,
    }
}

enum DecimalMethod {
    Fixed,
    Precision,
    Exponential,
}

fn format_decimal(vm: &mut Vm, args: &[JsValue], method: DecimalMethod) -> JsValue {
    use DecimalMethod::*;
    let Some(n) = this_number_value(vm) else {
        return JsValue::Undefined;
    };
    let digits = match args.first() {
        None | Some(JsValue::Undefined) => None,
        Some(arg) => {
            let Some(d) = to_number_arg(vm, arg) else {
                return JsValue::Undefined;
            };
            Some(if d.is_nan() { 0.0 } else { trunc_f64(d) })
        }
    };
    // All three coerce the argument, but only toFixed checks the range
    // before returning the string for a non-finite receiver.
    if (!n.is_finite() && !matches!(method, Fixed))
        || (digits.is_none() && matches!(method, Precision))
    {
        return JsValue::String(format_number(n).into());
    }
    let minimum = if matches!(method, Precision) {
        1.0
    } else {
        0.0
    };
    if digits.is_some_and(|d| !(minimum..=100.0).contains(&d)) {
        let msg = match method {
            Fixed => "toFixed() digits must be between 0 and 100",
            Precision => "toPrecision() precision must be between 1 and 100",
            Exponential => "toExponential() fractionDigits must be between 0 and 100",
        };
        let err = vm.make_range_error(msg);
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    let digits = digits.map(|d| d as usize);
    JsValue::String(match method {
        Fixed if !n.is_finite() || n.abs() >= 1e21 => format_number(n).into(),
        Fixed => decimal::fixed(n, digits.unwrap_or(0)).into(),
        Precision => decimal::scientific(n, digits.map(|d| d - 1), true).into(),
        Exponential => decimal::scientific(n, digits, false).into(),
    })
}

pub fn number_to_fixed(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    format_decimal(vm, args, DecimalMethod::Fixed)
}

pub fn number_to_precision(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    format_decimal(vm, args, DecimalMethod::Precision)
}

pub fn number_to_exponential(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    format_decimal(vm, args, DecimalMethod::Exponential)
}

/// `Number.isSafeInteger(value)`
pub fn number_is_safe_integer(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first() {
        Some(JsValue::Number(n)) => JsValue::Bool(
            !n.is_nan() && !n.is_infinite() && *n == trunc_f64(*n) && n.abs() <= 9007199254740991.0,
        ),
        _ => JsValue::Bool(false),
    }
}

/// `Number.parseFloat(string)`
pub fn number_parse_float(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    super::native_globals::global_parse_float(vm, args)
}

/// `Number.parseInt(string, radix)`
pub fn number_parse_int(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    super::native_globals::global_parse_int(vm, args)
}
