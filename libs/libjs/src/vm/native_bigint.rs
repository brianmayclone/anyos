//! BigInt (ECMAScript 21.2).
use super::{native_fn_with_length, native_intl, Vm};
use crate::value::*;
use alloc::string::String;
use alloc::vec::Vec;

pub(super) fn install(vm: &mut Vm) {
    let ctor = native_fn_with_length("BigInt", constructor, 1);
    ctor.set_property("asIntN".into(), native_fn_with_length("asIntN", as_int_n, 2));
    ctor.set_property("asUintN".into(), native_fn_with_length("asUintN", as_uint_n, 2));
    {
        let mut proto = vm.bigint_proto.borrow_mut();
        proto.prototype = Some(vm.object_proto.clone());
        proto.set_hidden("constructor".into(), ctor.clone());
        proto.set_hidden("toString".into(), native_fn_with_length("toString", to_string, 0));
        proto.set_hidden("toLocaleString".into(), native_fn_with_length("toLocaleString", to_locale_string, 0));
        proto.set_hidden("valueOf".into(), native_fn_with_length("valueOf", value_of, 0));
    }
    let proto = vm.bigint_proto.clone();
    if let JsValue::Function(function) = &ctor {
        function.borrow_mut().prototype = Some(proto.clone());
    }
    ctor.set_property("prototype".into(), JsValue::Object(proto));
    vm.set_global("BigInt", ctor);
}

/// StringToBigInt: surrounding white space, a sign for decimal digits only,
/// and the prefixes of numeric literals. Empty text is zero.
pub(super) fn parse(text: &str) -> Option<JsBigInt> {
    let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if text.is_empty() {
        return Some(JsBigInt::zero());
    }
    let radix = match text.as_bytes() {
        [b'0', b'x' | b'X', ..] => 16,
        [b'0', b'o' | b'O', ..] => 8,
        [b'0', b'b' | b'B', ..] => 2,
        _ => return JsBigInt::from_str(text.strip_prefix('+').filter(|t| !t.starts_with('-')).unwrap_or(text)),
    };
    let digits = &text[2..];
    if digits.is_empty() {
        return None;
    }
    let mut words = Vec::new();
    for digit in digits.chars() {
        mul_by_u32(&mut words, radix);
        add_u32(&mut words, digit.to_digit(radix)?);
    }
    while words.last() == Some(&0) {
        words.pop();
    }
    Some(JsBigInt { negative: false, digits: words })
}

/// The exact value of an integral Number.
fn from_number(number: f64) -> Option<JsBigInt> {
    if number.abs() < 9007199254740992.0 {
        let integer = number as i64;
        return (integer as f64 == number).then(|| JsBigInt::from_i64(integer));
    }
    if !number.is_finite() {
        return None;
    }
    let bits = number.to_bits();
    let mantissa = JsBigInt::from_i64((bits & ((1 << 52) - 1) | 1 << 52) as i64);
    let exponent = (bits >> 52 & 0x7ff) as i64 - 1075;
    let value = mantissa.shift(&JsBigInt::from_i64(exponent), true)?;
    Some(if number < 0.0 { value.neg() } else { value })
}

fn throw(vm: &mut Vm, error: JsValue) -> Option<JsBigInt> {
    vm.throw_native(error);
    None
}

/// ToBigInt, which unlike `BigInt()` refuses Numbers.
pub(super) fn to_bigint(vm: &mut Vm, value: &JsValue) -> Option<JsBigInt> {
    let value = vm.to_primitive_for_op(value.clone(), "number");
    if vm.pending_exception.is_some() {
        return None;
    }
    match &value {
        JsValue::BigInt(value) => Some((**value).clone()),
        JsValue::Bool(value) => Some(JsBigInt::from_i64(*value as i64)),
        JsValue::String(text) if !super::is_symbol_value(&value) => parse(text).or_else(|| {
            let error = vm.make_syntax_error(&alloc::format!("Cannot convert {text} to a BigInt"));
            throw(vm, error)
        }),
        _ => {
            let shown = if super::is_symbol_value(&value) { "a Symbol".into() } else { value.to_js_string() };
            let error = vm.make_type_error(&alloc::format!("Cannot convert {shown} to a BigInt"));
            throw(vm, error)
        }
    }
}

fn answer(value: Option<JsBigInt>) -> JsValue {
    value.map_or(JsValue::Undefined, |value| JsValue::BigInt(value.into()))
}

fn constructor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = vm.to_primitive_for_op(args.first().cloned().unwrap_or(JsValue::Undefined), "number");
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    let JsValue::Number(number) = value else { return answer(to_bigint(vm, &value)) };
    answer(from_number(number).or_else(|| {
        let text = value.to_js_string();
        let error = vm.make_range_error(&alloc::format!(
            "The number {text} cannot be converted to a BigInt because it is not an integer"
        ));
        throw(vm, error)
    }))
}

/// The value modulo 2^bits. None if the result would be too large.
pub(super) fn wrap(value: &JsBigInt, bits: u64, signed: bool) -> Option<JsBigInt> {
    if bits == 0 {
        return Some(JsBigInt::zero());
    }
    if bits > value.digits.len() as u64 * 32 + 1 && (signed || !value.negative) {
        return Some(value.clone());
    }
    if bits > 1 << 30 {
        return None;
    }
    let one = JsBigInt::from_i64(1);
    let size = one.shift(&JsBigInt::from_i64(bits as i64), true)?;
    let low = value.bitwise(&size.sub(&one), |a, b| a & b);
    let top = low.digits.get((bits as usize - 1) / 32).is_some_and(|word| word >> ((bits - 1) % 32) & 1 == 1);
    Some(if signed && top { low.sub(&size) } else { low })
}

fn wrapped(vm: &mut Vm, args: &[JsValue], signed: bool) -> JsValue {
    let bits = args.first().cloned().unwrap_or(JsValue::Undefined);
    let bits = super::native_array::to_number_vm(vm, &bits);
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    let bits = if bits.is_nan() { 0.0 } else { super::native_math::trunc_f64(bits) };
    if !(0.0..=9007199254740991.0).contains(&bits) {
        let error = vm.make_range_error("Invalid value: not (convertible to) a safe integer");
        return answer(throw(vm, error));
    }
    let Some(value) = to_bigint(vm, args.get(1).unwrap_or(&JsValue::Undefined)) else { return JsValue::Undefined };
    answer(wrap(&value, bits as u64, signed).or_else(|| {
        let error = vm.make_range_error("Maximum BigInt size exceeded");
        throw(vm, error)
    }))
}

fn as_int_n(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    wrapped(vm, args, true)
}

fn as_uint_n(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    wrapped(vm, args, false)
}

fn this_value(vm: &mut Vm, method: &str) -> Option<JsBigInt> {
    let value = match &vm.current_this {
        JsValue::BigInt(value) => Some((**value).clone()),
        JsValue::Object(object) => match object.borrow().primitive_value.as_deref() {
            Some(JsValue::BigInt(value)) => Some((**value).clone()),
            _ => None,
        },
        _ => None,
    };
    value.or_else(|| {
        let error = vm.make_type_error(&alloc::format!("BigInt.prototype.{method} requires that 'this' be a BigInt"));
        throw(vm, error)
    })
}

fn value_of(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    answer(this_value(vm, "valueOf"))
}

fn to_string(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(value) = this_value(vm, "toString") else { return JsValue::Undefined };
    let radix = match args.first() {
        None | Some(JsValue::Undefined) => 10.0,
        Some(radix) => super::native_math::trunc_f64(super::native_array::to_number_vm(vm, &radix.clone())),
    };
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    if !(2.0..=36.0).contains(&radix) {
        let error = vm.make_range_error("toString() radix must be between 2 and 36");
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    JsValue::String(value.to_string_radix(radix as u32).into())
}

fn to_locale_string(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(value) = this_value(vm, "toLocaleString") else { return JsValue::Undefined };
    let number = value.to_f64();
    if number.abs() <= 9007199254740991.0 {
        return native_intl::format_localized_number(vm, args, number);
    }
    // Formatting works on Numbers. Take the separator from it and group the
    // exact digits.
    let sample = native_intl::format_localized_number(vm, args, 1234567.0).to_js_string();
    let separator: String = sample.chars().skip(1).take_while(|c| !c.is_numeric()).collect();
    let digits = value.to_string_radix(10);
    let (sign, digits) = digits.strip_prefix('-').map_or(("", digits.as_str()), |rest| ("-", rest));
    let mut text = String::from(sign);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at) % 3 == 0 {
            text.push_str(&separator);
        }
        text.push(digit);
    }
    JsValue::String(text.into())
}

#[cfg(test)]
#[test]
fn bigints_follow_the_specification() {
    let mut engine = crate::JsEngine::new();
    engine.eval(r#"
        const t = f => { try { return String(f()) } catch (e) { return e.name } };
        console.log([BigInt(' 12 '), BigInt('0xff'), BigInt('0b11'), BigInt(''), BigInt('+5'), BigInt(1e20), BigInt(-(2 ** 70))].join());
        console.log([t(() => BigInt('+-5')), t(() => BigInt('0x')), t(() => BigInt(1.5)), t(() => BigInt(NaN)), t(() => BigInt(null)), t(() => new BigInt(1))].join());
        console.log([BigInt.asIntN(8, 255n), BigInt.asUintN(8, -1n), BigInt.asIntN(64, 2n ** 63n), BigInt.asUintN(64, -1n), BigInt.asIntN(200, -5n), BigInt.asIntN(3, 25n), BigInt.asUintN(0, 7n), t(() => BigInt.asIntN(8, 1))].join());
        const o = Object(3n);
        console.log([typeof o, o + 4n, o instanceof BigInt, BigInt.prototype.valueOf.call(o), t(() => BigInt.prototype.valueOf.call(3)), (255n).toString(16), (5n).constructor === BigInt, 0xffn, t(() => (1n).toString(1)), Object.prototype.toString.call(1n)].join());
        console.log((12345678901234567890n).toLocaleString('de-DE'), (1234n).toLocaleString('en-US'));
        BigInt.prototype.toJSON = function () { return this.toString() };
        console.log(JSON.stringify({ a: 1n }));
    "#);
    assert_eq!(engine.console_output(), [
        "12,255,3,0,5,100000000000000000000,-1180591620717411303424",
        "SyntaxError,SyntaxError,RangeError,RangeError,TypeError,TypeError",
        "-1,255,-9223372036854775808,18446744073709551615,-5,1,0,TypeError",
        "object,7,true,3,TypeError,ff,true,255,RangeError,[object BigInt]",
        "12.345.678.901.234.567.890 1,234",
        "{\"a\":\"1\"}",
    ]);
}
