//! Global functions and type constructors:
//! parseInt, parseFloat, isNaN, isFinite, encodeURIComponent,
//! decodeURIComponent, Object, Array, String, Number, Boolean.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::Vm;
use crate::ast::*;
use crate::compiler::Compiler;
use crate::lexer::Lexer;
use crate::parser::Parser;
use crate::value::*;

// ═══════════════════════════════════════════════════════════
// Global functions
// ═══════════════════════════════════════════════════════════

pub fn global_parse_int(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::strings(vm, args, &[0]) else { return JsValue::Undefined };
    let Some(args) = &super::native_string::numbers(vm, args, &[1]) else { return JsValue::Undefined };
    let s = args.first().map(|v| v.to_js_string()).unwrap_or_default();
    let radix = args.get(1).map(|v| v.to_number() as u32).unwrap_or(0);
    let s = s.trim_matches(crate::regexp::is_whitespace);

    if s.is_empty() {
        return JsValue::Number(f64::NAN);
    }

    let (negative, s) = if s.starts_with('-') {
        (true, &s[1..])
    } else if s.starts_with('+') {
        (false, &s[1..])
    } else {
        (false, s)
    };

    let actual_radix = if radix == 0 {
        if s.starts_with("0x") || s.starts_with("0X") {
            16
        } else {
            10
        }
    } else {
        radix
    };

    let digits = if actual_radix == 16 && (s.starts_with("0x") || s.starts_with("0X")) {
        &s[2..]
    } else {
        s
    };

    if actual_radix < 2 || actual_radix > 36 {
        return JsValue::Number(f64::NAN);
    }

    let mut result: f64 = 0.0;
    let mut found = false;
    for b in digits.bytes() {
        let digit = match b {
            b'0'..=b'9' => (b - b'0') as u32,
            b'a'..=b'z' => (b - b'a' + 10) as u32,
            b'A'..=b'Z' => (b - b'A' + 10) as u32,
            _ => break,
        };
        if digit >= actual_radix {
            break;
        }
        result = result * actual_radix as f64 + digit as f64;
        found = true;
    }

    if !found {
        return JsValue::Number(f64::NAN);
    }
    JsValue::Number(if negative { -result } else { result })
}

pub fn global_parse_float(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(s) = super::native_string::arg_to_string_checked(vm, args.first().unwrap_or(&JsValue::Undefined)) else {
        return JsValue::Undefined;
    };
    JsValue::Number(parse_js_float_prefix(&s))
}

fn parse_js_float_prefix(s: &str) -> f64 {
    let s = s.trim_start_matches(crate::regexp::is_whitespace);
    if s.is_empty() {
        return f64::NAN;
    }

    let bytes = s.as_bytes();
    let mut i = 0usize;
    if matches!(bytes.get(i), Some(b'+' | b'-')) {
        i += 1;
    }
    let sign_end = i;

    if s[sign_end..].starts_with("Infinity") {
        return if bytes.first() == Some(&b'-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }

    let mut has_digits = false;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
        has_digits = true;
    }

    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
            has_digits = true;
        }
    }

    if !has_digits {
        return f64::NAN;
    }

    let number_end = i;
    if i < bytes.len() && matches!(bytes[i], b'e' | b'E') {
        let exp_start = i;
        i += 1;
        if i < bytes.len() && matches!(bytes[i], b'+' | b'-') {
            i += 1;
        }
        let exp_digits_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp_digits_start {
            i = exp_start;
        }
    }

    let end = i.max(number_end);
    parse_js_float(&s[..end])
}

pub fn global_is_nan(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(n) = super::native_string::arg_to_number_checked(vm, args.first().unwrap_or(&JsValue::Undefined)) else {
        return JsValue::Undefined;
    };
    JsValue::Bool(n.is_nan())
}

pub fn global_is_finite(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(n) = super::native_string::arg_to_number_checked(vm, args.first().unwrap_or(&JsValue::Undefined)) else {
        return JsValue::Undefined;
    };
    JsValue::Bool(n.is_finite())
}

/// Legacy escape/unescape use UTF-16 code units, not URI UTF-8 bytes.
pub(super) fn global_escape(vm:&mut Vm, args:&[JsValue])->JsValue {
    use core::fmt::Write;
    let Some(input) = super::native_string::arg_to_string_checked(vm, args.first().unwrap_or(&JsValue::Undefined))
        else {return JsValue::Undefined;};
    let mut out = String::new();
    for unit in crate::units::units(&input) {
        let byte=unit as u8;
        if unit < 128 && (byte.is_ascii_alphanumeric() || b"@*_+-./".contains(&byte)) {
            out.push(byte as char);
        } else if unit < 256 {
            let _ = write!(out,"%{unit:02X}");
        } else {
            let _ = write!(out,"%u{unit:04X}");
        }
    }
    JsValue::String(out.into())
}

pub(super) fn global_unescape(vm:&mut Vm, args:&[JsValue])->JsValue {
    let Some(input) = super::native_string::arg_to_string_checked(vm, args.first().unwrap_or(&JsValue::Undefined))
        else {return JsValue::Undefined;};
    let mut units=Vec::new();
    let mut rest = input.as_str();
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        if c=='%' {
            let (n,digits) = if let Some(after)=rest.strip_prefix('u') {(5,after.get(..4))} else {(2,rest.get(..2))};
            if let Some(digits)=digits.filter(|s|s.bytes().all(|b|b.is_ascii_hexdigit())) {
                if let Ok(value)=u16::from_str_radix(digits,16) {
                    units.push(value);
                    rest=&rest[n..];
                    continue;
                }
            }
        }
        units.extend(crate::units::units(c.encode_utf8(&mut [0; 4])));
    }
    JsValue::String(crate::units::from_units(units.into_iter()).into())
}

pub fn global_encode_uri_component(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::strings(vm, args, &[0]) else { return JsValue::Undefined };
    let s = args.first().map(|v| v.to_js_string()).unwrap_or_default();
    JsValue::String(percent_encode_uri(&s, true).into())
}

pub fn global_encode_uri(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::strings(vm, args, &[0]) else { return JsValue::Undefined };
    let s = args.first().map(|v| v.to_js_string()).unwrap_or_default();
    JsValue::String(percent_encode_uri(&s, false).into())
}

fn percent_encode_uri(s: &str, component: bool) -> String {
    let mut result = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => {
                result.push(b as char);
            }
            b';' | b',' | b'/' | b'?' | b':' | b'@' | b'&' | b'=' | b'+' | b'$' | b'#'
                if !component =>
            {
                result.push(b as char);
            }
            _ => {
                result.push('%');
                result.push(hex_digit(b >> 4));
                result.push(hex_digit(b & 0x0F));
            }
        }
    }
    result
}

pub fn global_decode_uri_component(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::strings(vm, args, &[0]) else { return JsValue::Undefined };
    let s = args.first().map(|v| v.to_js_string()).unwrap_or_default();
    match percent_decode_uri(&s, false) {
        Some(text) => JsValue::string(text),
        None => {
            vm.throw_native(vm.make_uri_error("URI malformed"));
            JsValue::Undefined
        }
    }
}

pub fn global_decode_uri(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::strings(vm, args, &[0]) else { return JsValue::Undefined };
    let s = args.first().map(|v| v.to_js_string()).unwrap_or_default();
    match percent_decode_uri(&s, true) {
        Some(text) => JsValue::string(text),
        None => {
            vm.throw_native(vm.make_uri_error("URI malformed"));
            JsValue::Undefined
        }
    }
}

/// None if a percent sign is not followed by the bytes of a character.
fn percent_decode_uri(s: &str, preserve_reserved: bool) -> Option<String> {
    let bytes = s.as_bytes();
    let byte_at = |at: usize| {
        (*bytes.get(at)? == b'%').then_some(())?;
        Some(from_hex(*bytes.get(at + 1)?)? << 4 | from_hex(*bytes.get(at + 2)?)?)
    };
    let mut result = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(next) = s[i..].find('%') {
        result.push_str(&s[i..i + next]);
        i += next;
        let first = byte_at(i)?;
        let len = match first {
            0..=0x7f => 1,
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => return None,
        };
        if preserve_reserved && is_uri_reserved(first) {
            result.push_str(&s[i..i + 3]);
        } else {
            let mut character = [0u8; 4];
            for (at, byte) in character[..len].iter_mut().enumerate() {
                *byte = byte_at(i + 3 * at)?;
            }
            result.push_str(core::str::from_utf8(&character[..len]).ok()?);
        }
        i += 3 * len;
    }
    result.push_str(&s[i..]);
    Some(result)
}

fn is_uri_reserved(b: u8) -> bool {
    matches!(
        b,
        b';' | b',' | b'/' | b'?' | b':' | b'@' | b'&' | b'=' | b'+' | b'$' | b'#'
    )
}

// ═══════════════════════════════════════════════════════════
// Type constructors
// ═══════════════════════════════════════════════════════════

/// `Object()` / `new Object()` — returns an empty object or wraps a value.
pub fn ctor_object(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = args.first().unwrap_or(&JsValue::Undefined);
    let (tag, proto) = match value {
        JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_) => return value.clone(),
        JsValue::String(_) if super::is_symbol_value(value) => ("__symbol__", &vm.symbol_proto),
        JsValue::String(_) => ("__string__", &vm.string_proto),
        JsValue::Number(_) => ("__number__", &vm.number_proto),
        JsValue::Bool(_) => ("__boolean__", &vm.boolean_proto),
        JsValue::BigInt(_) => ("__bigint__", &vm.bigint_proto),
        _ => {
            let obj = JsValue::new_object();
            if let JsValue::Object(rc) = &obj {
                rc.borrow_mut().prototype = Some(vm.object_proto.clone());
            }
            return obj;
        }
    };
    let obj = JsValue::new_object();
    if let JsValue::Object(rc) = &obj {
        let mut wrapper = rc.borrow_mut();
        wrapper.prototype = Some(proto.clone());
        wrapper.internal_tag = Some(String::from(tag));
        wrapper.primitive_value = Some(Box::new(value.clone()));
    }
    obj
}

/// `Array(len)` / `Array(...items)` / `new Array(...)`.
pub fn ctor_array(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if args.len() == 1 {
        if let JsValue::Number(n) = &args[0] {
            let len = *n as usize;
            // Sparse: only set the logical length, allocate nothing.
            let mut arr = JsArray::new();
            arr.length = len;
            return JsValue::Array(Rc::new(RefCell::new(arr)));
        }
    }
    JsValue::Array(Rc::new(RefCell::new(JsArray::from_vec(args.to_vec()))))
}

/// `String(value)` — converts to string.
pub fn ctor_string(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let s = args
        .first()
        .map(|v| {
            let prim = match v {
                JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_) => {
                    vm.to_primitive_for_op(v.clone(), "string")
                }
                _ => v.clone(),
            };
            if super::is_symbol_value(&prim) {
                super::native_string::symbol_display_name(&prim.to_js_string())
            } else {
                prim.to_js_string()
            }
        })
        .unwrap_or_default();
    // Only constructor calls entered via `new` may create wrapper objects.
    if vm.is_in_constructor_call() {
        if let JsValue::Object(obj) = vm.current_this.clone() {
            let mut o = obj.borrow_mut();
            o.internal_tag = Some(String::from("__string__"));
            o.primitive_value = Some(Box::new(JsValue::String(s.into())));
            drop(o);
            return JsValue::Object(obj);
        }
    }
    // Called as plain function: return primitive
    JsValue::String(s.into())
}

/// `Number(value)` — converts to number.
pub fn ctor_number(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let n = args.first().map(|v| super::native_array::to_number_vm(vm, v)).unwrap_or(0.0);
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    // Only constructor calls entered via `new` may create wrapper objects.
    if vm.is_in_constructor_call() {
        if let JsValue::Object(obj) = vm.current_this.clone() {
            let mut o = obj.borrow_mut();
            o.internal_tag = Some(String::from("__number__"));
            o.primitive_value = Some(Box::new(JsValue::Number(n)));
            drop(o);
            return JsValue::Object(obj);
        }
    }
    // Called as plain function: return primitive
    JsValue::Number(n)
}

fn strict_code_contains_with(stmts: &[Stmt], inherited_strict: bool) -> bool {
    let mut is_strict = inherited_strict;
    if let Some(Stmt::Expr(Expr::String(s))) = stmts.first() {
        if s == "use strict" {
            is_strict = true;
        }
    }
    stmts
        .iter()
        .any(|stmt| stmt_contains_strict_with(stmt, is_strict))
}

fn stmt_contains_strict_with(stmt: &Stmt, is_strict: bool) -> bool {
    match stmt {
        Stmt::With { .. } => is_strict,
        Stmt::Block(stmts) => strict_code_contains_with(stmts, is_strict),
        Stmt::If {
            consequent,
            alternate,
            ..
        } => {
            stmt_contains_strict_with(consequent, is_strict)
                || alternate
                    .as_ref()
                    .map(|alt| stmt_contains_strict_with(alt, is_strict))
                    .unwrap_or(false)
        }
        Stmt::While { body, .. } | Stmt::DoWhile { body, .. } | Stmt::Labeled { body, .. } => {
            stmt_contains_strict_with(body, is_strict)
        }
        Stmt::For { body, .. } | Stmt::ForIn { body, .. } | Stmt::ForOf { body, .. } => {
            stmt_contains_strict_with(body, is_strict)
        }
        Stmt::Switch { cases, .. } => cases
            .iter()
            .flat_map(|c| c.consequent.iter())
            .any(|s| stmt_contains_strict_with(s, is_strict)),
        Stmt::Try {
            block,
            catch,
            finally,
        } => {
            strict_code_contains_with(block, is_strict)
                || catch
                    .as_ref()
                    .map(|clause| strict_code_contains_with(&clause.body, is_strict))
                    .unwrap_or(false)
                || finally
                    .as_ref()
                    .map(|body| strict_code_contains_with(body, is_strict))
                    .unwrap_or(false)
        }
        Stmt::FunctionDecl { body, .. } => strict_code_contains_with(body, is_strict),
        Stmt::VarDecl { decls, .. } => decls.iter().any(|d| {
            d.init
                .as_ref()
                .map(|e| expr_contains_strict_with(e, is_strict))
                .unwrap_or(false)
        }),
        Stmt::Expr(expr) => expr_contains_strict_with(expr, is_strict),
        _ => false,
    }
}

fn expr_contains_strict_with(expr: &Expr, is_strict: bool) -> bool {
    match expr {
        Expr::FunctionExpr { body, .. }
        | Expr::Arrow {
            body: ArrowBody::Block(body),
            ..
        } => strict_code_contains_with(body, is_strict),
        Expr::Arrow {
            body: ArrowBody::Expr(expr),
            ..
        } => expr_contains_strict_with(expr, is_strict),
        Expr::Assign { left, right, .. } => {
            expr_contains_strict_with(left, is_strict)
                || expr_contains_strict_with(right, is_strict)
        }
        Expr::Binary { left, right, .. }
        | Expr::Logical { left, right, .. }
        | Expr::Index {
            object: left,
            index: right,
        } => {
            expr_contains_strict_with(left, is_strict)
                || expr_contains_strict_with(right, is_strict)
        }
        Expr::Unary { argument: expr, .. }
        | Expr::Await(expr)
        | Expr::Yield(Some(expr))
        | Expr::YieldDelegate(expr)
        | Expr::Spread(expr)
        | Expr::Void(expr)
        | Expr::Typeof(expr)
        | Expr::Delete(expr) => expr_contains_strict_with(expr, is_strict),
        Expr::Call { callee, arguments } | Expr::New { callee, arguments } => {
            expr_contains_strict_with(callee, is_strict)
                || arguments
                    .iter()
                    .any(|arg| expr_contains_strict_with(arg, is_strict))
        }
        Expr::Member { object, .. } | Expr::OptionalChain { object, .. } => {
            expr_contains_strict_with(object, is_strict)
        }
        Expr::OptionalCall { callee, arguments } => {
            expr_contains_strict_with(callee, is_strict)
                || arguments
                    .iter()
                    .any(|arg| expr_contains_strict_with(arg, is_strict))
        }
        Expr::Array(items) => items
            .iter()
            .flatten()
            .any(|e| expr_contains_strict_with(e, is_strict)),
        Expr::Object(props) => props.iter().any(|p| {
            let key_has_with = match &p.key {
                PropKey::Computed(expr) => expr_contains_strict_with(expr, is_strict),
                _ => false,
            };
            key_has_with || expr_contains_strict_with(&p.value, is_strict)
        }),
        Expr::Conditional {
            test,
            consequent,
            alternate,
        } => {
            expr_contains_strict_with(test, is_strict)
                || expr_contains_strict_with(consequent, is_strict)
                || expr_contains_strict_with(alternate, is_strict)
        }
        Expr::Sequence(exprs) => exprs
            .iter()
            .any(|e| expr_contains_strict_with(e, is_strict)),
        Expr::ClassExpr { body, .. } => body.iter().any(|member| {
            let key_has_with = match &member.key {
                PropKey::Computed(expr) => expr_contains_strict_with(expr, true),
                _ => false,
            };
            key_has_with
                || match &member.kind {
                    ClassMemberKind::Method { body, .. }
                    | ClassMemberKind::Constructor { body, .. }
                    | ClassMemberKind::Getter { body }
                    | ClassMemberKind::Setter { body, .. }
                    | ClassMemberKind::StaticBlock { body } => {
                        strict_code_contains_with(body, true)
                    }
                    ClassMemberKind::Property { value } => value
                        .as_ref()
                        .map(|expr| expr_contains_strict_with(expr, true))
                        .unwrap_or(false),
                }
        }),
        Expr::Template { expressions, .. } => expressions.iter().any(|e| expr_contains_strict_with(e, is_strict)),
        Expr::TaggedTemplate { tag, expressions, .. } => {
            expr_contains_strict_with(tag, is_strict)
                || expressions.iter().any(|e| expr_contains_strict_with(e, is_strict))
        }
        _ => false,
    }
}

/// `Function([arg1[, arg2[, ...argN]],] body)` — dynamically compiles a function.
///
/// This is a deliberately small but real implementation because many modern
/// sites use `new Function(code)()` for deferred actions or configuration hooks.
pub fn ctor_function(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    dynamic_function(vm, args, "function")
}

pub(super) fn ctor_async_function(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    dynamic_function(vm, args, "async function")
}

pub(super) fn dynamic_function(vm: &mut Vm, args: &[JsValue], kind: &str) -> JsValue {
    // The Function constructor converts each argument to source text, in
    // order. Code generators often pass objects with a custom toString().
    let mut parts = Vec::with_capacity(args.len());
    for value in args {
        let text = vm.to_primitive_for_op(value.clone(), "string");
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if super::is_symbol_value(&text) {
            let error = vm.make_type_error("Cannot convert a Symbol value to a string");
            vm.throw_native(error);
            return JsValue::Undefined;
        }
        parts.push(text.to_js_string());
    }
    let body = parts.pop().unwrap_or_default();
    let params = parts.join(",");

    let source = alloc::format!("({kind} anonymous({params}\n) {{\n{body}\n}})");

    let mut parser = Parser::from_source(&source);
    let program = parser.parse_program();
    if !parser.errors.is_empty() {
        let err = vm.make_syntax_error(&parser.errors[0]);
        vm.throw_native(err);
        return JsValue::Undefined;
    }
    if strict_code_contains_with(&program.body, false) {
        let err = vm.make_syntax_error("Strict mode code may not include a with statement");
        vm.throw_native(err);
        return JsValue::Undefined;
    }

    let mut compiler = Compiler::new();
    let mut chunk = compiler.compile_eval(&program);
    vm.names.adopt(&mut chunk);

    // Execute the compiled wrapper re-entrantly via call_value — the same
    // path global `eval` uses. `vm.execute()` must NOT be used here: it
    // resets exception/step state and runs the chunk against the *outer*
    // run-loop's target depth, so a `new Function(...)` evaluated inside a
    // callback kept executing the caller's bytecode and corrupted the
    // operand stack (visible afterwards as broken method dispatch, e.g.
    // "object.slice() is not a function" on every string method).
    let wrapper = JsValue::Function(alloc::rc::Rc::new(core::cell::RefCell::new(
        crate::value::JsFunction {
            name: Some(String::from("Function").into()),
            kind: crate::value::FnKind::Bytecode(alloc::rc::Rc::new(chunk)),
            object_proto: None,
            this_binding: None,
            upvalues: Captures::default(),
            prototype: None,
            own_props: crate::table::Table::new(),
            arity: None,
            extras: Default::default(),
        },
    )));
    vm.call_value(&wrapper, &[], JsValue::Undefined)
}

/// `Boolean(value)` — converts to boolean, or creates a wrapper object when called as `new`.
///
/// When called as `new Boolean(x)`, `vm.current_this` is the freshly allocated
/// object (set by `new_object()`).  We store the primitive value and return it
/// so the caller receives the wrapper.  When called as a plain function,
/// `current_this` is `undefined` and we return the primitive bool.
pub fn ctor_boolean(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let b = args.first().map(|v| v.to_boolean()).unwrap_or(false);
    if vm.is_in_constructor_call() {
        if let JsValue::Object(obj) = vm.current_this.clone() {
            let mut o = obj.borrow_mut();
            o.internal_tag = Some(String::from("__boolean__"));
            o.primitive_value = Some(Box::new(JsValue::Bool(b)));
            drop(o);
            return vm.current_this.clone();
        }
    }
    JsValue::Bool(b)
}

// ═══════════════════════════════════════════════════════════
// Boolean.prototype methods
// ═══════════════════════════════════════════════════════════

/// `Boolean.prototype.valueOf()` — returns the boolean primitive value.
/// Throws TypeError when called on a non-Boolean `this`.
pub fn boolean_value_of(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    match extract_bool_this(vm) {
        Some(v) => v,
        None => {
            let err = vm.make_type_error("Boolean.prototype.valueOf called on non-Boolean");
            vm.throw_native(err);
            JsValue::Undefined
        }
    }
}

/// `Boolean.prototype.toString()` — returns "true" or "false".
/// Throws TypeError when called on a non-Boolean `this`.
pub fn boolean_to_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    match extract_bool_this(vm) {
        Some(JsValue::Bool(true)) => JsValue::String(String::from("true").into()),
        Some(JsValue::Bool(false)) => JsValue::String(String::from("false").into()),
        Some(_) => JsValue::String(String::from("false").into()),
        None => {
            let err = vm.make_type_error("Boolean.prototype.toString called on non-Boolean");
            vm.throw_native(err);
            JsValue::Undefined
        }
    }
}

/// Try to extract the boolean value from `this`.
/// Returns `Some(Bool)` for Boolean primitives and `Boolean` wrapper objects.
/// Returns `None` for any other type (caller should throw TypeError).
fn extract_bool_this(vm: &Vm) -> Option<JsValue> {
    match &vm.current_this {
        JsValue::Bool(_) => Some(vm.current_this.clone()),
        JsValue::Object(obj) => {
            let o = obj.borrow();
            if o.internal_tag.as_deref() == Some("__boolean__") {
                return o.primitive_value.as_deref().cloned();
            } else {
                None
            }
        }
        _ => None,
    }
}

// ═══════════════════════════════════════════════════════════
// Number static methods
// ═══════════════════════════════════════════════════════════

/// `Number.isNaN(value)` — strict NaN check (no coercion).
pub fn number_is_nan(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first() {
        Some(JsValue::Number(n)) => JsValue::Bool(n.is_nan()),
        _ => JsValue::Bool(false),
    }
}

/// `Number.isFinite(value)` — strict finite check (no coercion).
pub fn number_is_finite(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first() {
        Some(JsValue::Number(n)) => JsValue::Bool(n.is_finite()),
        _ => JsValue::Bool(false),
    }
}

/// `Number.isInteger(value)` — true if value is a finite integer.
pub fn number_is_integer(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match args.first() {
        Some(JsValue::Number(n)) => JsValue::Bool(n.is_finite() && *n % 1.0 == 0.0),
        _ => JsValue::Bool(false),
    }
}

// ═══════════════════════════════════════════════════════════
// Helpers
// ═══════════════════════════════════════════════════════════

fn hex_digit(n: u8) -> char {
    match n {
        0..=9 => (b'0' + n) as char,
        10..=15 => (b'A' + n - 10) as char,
        _ => '0',
    }
}

fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
