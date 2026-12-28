// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! ArrayBuffer, DataView, and TypedArray implementations.
//!
//! Provides: ArrayBuffer, DataView, Int8Array, Uint8Array, Uint8ClampedArray,
//! Int16Array, Uint16Array, Int32Array, Uint32Array, Float32Array, Float64Array,
//! BigInt64Array, BigUint64Array.

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::native_math::{floor_f64, trunc_f64};
use super::Vm;
use crate::value::*;

// ── Internal tags ──

pub const ARRAYBUFFER_TAG: &str = "__arraybuffer__";
pub const DATAVIEW_TAG: &str = "__dataview__";
pub const TYPED_ARRAY_TAG: &str = "__typedarray__";

const BYTE_OFF_KEY: &str = "__byteOffset__";
const BYTE_LEN_KEY: &str = "__byteLength__";
const ELEM_SIZE_KEY: &str = "__elemSize__";

/// TypedArray element kind.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TypedArrayKind {
    Int8,
    Uint8,
    Uint8Clamped,
    Int16,
    Uint16,
    Int32,
    Uint32,
    Float32,
    Float64,
    BigInt64,
    BigUint64,
}

/// The part of a buffer a typed array shows.
#[derive(Clone, Debug)]
pub struct View {
    offset: usize,
    /// In bytes.
    length: usize,
    kind: TypedArrayKind,
}

impl View {
    /// How many elements it has.
    pub(crate) fn count(&self) -> usize {
        self.length / self.kind.bytes_per_element()
    }

    /// Where an element starts in a buffer of `size` bytes.
    #[inline]
    fn position(&self, index: usize, size: usize) -> Option<usize> {
        let width = self.kind.bytes_per_element();
        let at = index.checked_mul(width)?;
        let pos = self.offset.checked_add(at)?;
        (at.checked_add(width)? <= self.length && pos.checked_add(width)? <= size).then_some(pos)
    }
}

impl TypedArrayKind {
    /// The numbers `from_u8` knows.
    pub(super) const ALL: core::ops::RangeInclusive<u8> = 0..=10;

    /// Whether the elements are BigInts and not numbers.
    fn is_bigint(self) -> bool {
        matches!(self, Self::BigInt64 | Self::BigUint64)
    }
    pub fn bytes_per_element(self) -> usize {
        match self {
            Self::Int8 | Self::Uint8 | Self::Uint8Clamped => 1,
            Self::Int16 | Self::Uint16 => 2,
            Self::Int32 | Self::Uint32 | Self::Float32 => 4,
            Self::Float64 | Self::BigInt64 | Self::BigUint64 => 8,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Int8 => "Int8Array",
            Self::Uint8 => "Uint8Array",
            Self::Uint8Clamped => "Uint8ClampedArray",
            Self::Int16 => "Int16Array",
            Self::Uint16 => "Uint16Array",
            Self::Int32 => "Int32Array",
            Self::Uint32 => "Uint32Array",
            Self::Float32 => "Float32Array",
            Self::Float64 => "Float64Array",
            Self::BigInt64 => "BigInt64Array",
            Self::BigUint64 => "BigUint64Array",
        }
    }
    pub(super) fn to_u8(self) -> u8 {
        match self {
            Self::Int8 => 0,
            Self::Uint8 => 1,
            Self::Uint8Clamped => 2,
            Self::Int16 => 3,
            Self::Uint16 => 4,
            Self::Int32 => 5,
            Self::Uint32 => 6,
            Self::Float32 => 7,
            Self::Float64 => 8,
            Self::BigInt64 => 9,
            Self::BigUint64 => 10,
        }
    }
    pub(super) fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Int8,
            1 => Self::Uint8,
            2 => Self::Uint8Clamped,
            3 => Self::Int16,
            4 => Self::Uint16,
            5 => Self::Int32,
            6 => Self::Uint32,
            7 => Self::Float32,
            9 => Self::BigInt64,
            10 => Self::BigUint64,
            _ => Self::Float64,
        }
    }
}

// ── Shared buffer storage ──
// We store the raw bytes in a `Vec<u8>` wrapped in `Rc<RefCell<>>` so that
// multiple TypedArray views and DataView can share the same backing buffer.

/// Create an ArrayBuffer object.
pub fn create_arraybuffer(vm: &mut Vm, byte_length: usize) -> JsValue {
    let mut buf = Vec::new();
    if buf.try_reserve_exact(byte_length).is_err() {
        return invalid_view(vm);
    }
    buf.resize(byte_length, 0);
    let buf_rc = Rc::new(RefCell::new(buf));

    let mut obj = JsObject::with_tag(ARRAYBUFFER_TAG);
    obj.prototype = Some(vm.array_buffer_proto.clone());
    obj.buffer_data = Some(buf_rc);
    obj.set_hidden(String::from("byteLength"),
        JsValue::Number(byte_length as f64),
    );

    JsValue::Object(Rc::new(RefCell::new(obj)))
}

/// Get buffer from an ArrayBuffer JsValue.
pub fn get_buffer(val: &JsValue) -> Option<Rc<RefCell<Vec<u8>>>> {
    if let JsValue::Object(obj) = val {
        let o = obj.borrow();
        if o.internal_tag.as_deref() == Some(ARRAYBUFFER_TAG) {
            return o.buffer_data.clone();
        }
    }
    None
}

/// Get buffer from a TypedArray JsValue.
pub fn get_typed_array_info(
    val: &JsValue,
) -> Option<(Rc<RefCell<Vec<u8>>>, usize, usize, TypedArrayKind)> {
    if let JsValue::Object(obj) = val {
        let o = obj.borrow();
        let &View { offset: byte_offset, length: byte_length, kind } = o.view.as_deref()?;
        let buf = o.buffer_data.clone()?;
        if byte_offset.checked_add(byte_length)? > buf.borrow().len() {
            return None;
        }
        Some((buf, byte_offset, byte_length, kind))
    } else {
        None
    }
}

// ── Read/Write helpers for typed arrays ──

fn read_element(buf: &[u8], offset: usize, kind: TypedArrayKind) -> f64 {
    let b = &buf[offset..];
    match kind {
        TypedArrayKind::Int8 => b[0] as i8 as f64,
        TypedArrayKind::Uint8 | TypedArrayKind::Uint8Clamped => b[0] as f64,
        TypedArrayKind::Int16 => i16::from_le_bytes([b[0], b[1]]) as f64,
        TypedArrayKind::Uint16 => u16::from_le_bytes([b[0], b[1]]) as f64,
        TypedArrayKind::Int32 => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
        TypedArrayKind::Uint32 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
        TypedArrayKind::Float32 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
        TypedArrayKind::Float64 => {
            f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
        }
        TypedArrayKind::BigInt64 => word(b) as i64 as f64,
        TypedArrayKind::BigUint64 => word(b) as f64,
    }
}

fn word(bytes: &[u8]) -> u64 {
    let mut word = [0; 8];
    word.copy_from_slice(&bytes[..8]);
    u64::from_le_bytes(word)
}

/// The element as scripts see it.
fn load_element(buf: &[u8], offset: usize, kind: TypedArrayKind) -> JsValue {
    match kind {
        TypedArrayKind::BigInt64 => {
            let value = word(&buf[offset..]) as i64;
            bigint(value < 0, value.unsigned_abs())
        }
        TypedArrayKind::BigUint64 => bigint(false, word(&buf[offset..])),
        _ => JsValue::Number(read_element(buf, offset, kind)),
    }
}

/// Convert a value for the element type and store it. False leaves an
/// exception pending. The conversion may run code of the page, so the buffer
/// is only borrowed afterwards.
fn store_element(vm: &mut Vm, buf: &RefCell<Vec<u8>>, offset: usize, kind: TypedArrayKind, value: &JsValue) -> bool {
    let number = match value {
        JsValue::Number(number) if !kind.is_bigint() => *number,
        _ if kind.is_bigint() => {
            let Some(value) = super::native_bigint::to_bigint(vm, value) else { return false };
            if let Some(place) = buf.borrow_mut().get_mut(offset..offset + 8) {
                place.copy_from_slice(&low_word(&value).to_le_bytes());
            }
            return true;
        }
        _ => super::native_array::to_number_vm(vm, value),
    };
    if vm.pending_exception.is_some() {
        return false;
    }
    let mut bytes = buf.borrow_mut();
    // The conversion may have taken the bytes away.
    if offset + kind.bytes_per_element() <= bytes.len() {
        write_element(&mut bytes, offset, kind, number);
    }
    true
}

fn to_integer_or_zero(val: f64) -> f64 {
    if !val.is_finite() || val == 0.0 {
        0.0
    } else {
        trunc_f64(val)
    }
}

fn positive_mod_f64(val: f64, modulo: f64) -> f64 {
    if modulo == 0.0 {
        return 0.0;
    }
    let quotient = floor_f64(val / modulo);
    let mut rem = val - quotient * modulo;
    if rem < 0.0 {
        rem += modulo;
    }
    if rem >= modulo {
        rem -= modulo;
    }
    rem
}

fn to_uint_n(val: f64, modulo: f64) -> u32 {
    positive_mod_f64(to_integer_or_zero(val), modulo) as u32
}

fn to_uint8(val: f64) -> u8 {
    to_uint_n(val, 256.0) as u8
}

fn to_uint16(val: f64) -> u16 {
    to_uint_n(val, 65_536.0) as u16
}

fn to_uint32(val: f64) -> u32 {
    positive_mod_f64(to_integer_or_zero(val), 4_294_967_296.0) as u32
}

fn to_uint8_clamped(val: f64) -> u8 {
    if val.is_nan() || val <= 0.0 {
        0
    } else if val >= 255.0 {
        255
    } else {
        let floor = floor_f64(val);
        let frac = val - floor;
        if frac > 0.5 {
            (floor as u8) + 1
        } else if frac < 0.5 {
            floor as u8
        } else {
            let floor_u8 = floor as u8;
            if floor_u8 & 1 == 0 {
                floor_u8
            } else {
                floor_u8 + 1
            }
        }
    }
}

fn write_element(buf: &mut [u8], offset: usize, kind: TypedArrayKind, val: f64) {
    let b = &mut buf[offset..];
    match kind {
        TypedArrayKind::Int8 => {
            b[0] = to_uint8(val);
        }
        TypedArrayKind::Uint8 => {
            b[0] = to_uint8(val);
        }
        TypedArrayKind::Uint8Clamped => {
            b[0] = to_uint8_clamped(val);
        }
        TypedArrayKind::Int16 => {
            let bytes = (to_uint16(val) as i16).to_le_bytes();
            b[..2].copy_from_slice(&bytes);
        }
        TypedArrayKind::Uint16 => {
            let bytes = to_uint16(val).to_le_bytes();
            b[..2].copy_from_slice(&bytes);
        }
        TypedArrayKind::Int32 => {
            let bytes = (to_uint32(val) as i32).to_le_bytes();
            b[..4].copy_from_slice(&bytes);
        }
        TypedArrayKind::Uint32 => {
            let bytes = to_uint32(val).to_le_bytes();
            b[..4].copy_from_slice(&bytes);
        }
        TypedArrayKind::Float32 => {
            let bytes = (val as f32).to_le_bytes();
            b[..4].copy_from_slice(&bytes);
        }
        TypedArrayKind::Float64 => {
            let bytes = val.to_le_bytes();
            b[..8].copy_from_slice(&bytes);
        }
        // Numbers never reach these arrays, see `store_element`.
        TypedArrayKind::BigInt64 | TypedArrayKind::BigUint64 => {}
    }
}

// ── Create TypedArray ──

pub fn create_typed_array(vm: &mut Vm, kind: TypedArrayKind, args: &[JsValue]) -> JsValue {
    let elem_size = kind.bytes_per_element();

    // Determine the buffer and dimensions
    let (buf_val, byte_offset, length) = match args.first() {
        Some(JsValue::Number(n)) => {
            // new Uint8Array(length)
            let len = *n as usize;
            let Some(size) = len.checked_mul(elem_size) else {
                return invalid_view(vm);
            };
            if *n <= -1.0 || size > isize::MAX as usize {
                return invalid_view(vm);
            }
            let buf = create_arraybuffer(vm, size);
            (buf, 0usize, len)
        }
        Some(JsValue::Object(obj))
            if obj.borrow().internal_tag.as_deref() == Some(ARRAYBUFFER_TAG) =>
        {
            // new Uint8Array(buffer, byteOffset?, length?)
            let Some(args) = &super::native_string::numbers(vm, args, &[1, 2]) else { return JsValue::Undefined };
            let buf_val = JsValue::Object(obj.clone());
            let byte_off = args.get(1).map(|v| v.to_number() as usize).unwrap_or(0);
            let Some(data) = get_buffer(&buf_val) else {
                return JsValue::Undefined;
            };
            let bytes = data.borrow().len();
            let available = bytes.saturating_sub(byte_off);
            let count = args.get(2).filter(|v| !matches!(v, JsValue::Undefined));
            let len = count
                .map(|v| v.to_number() as usize)
                .unwrap_or(available / elem_size);
            if byte_off > bytes
                || byte_off % elem_size != 0
                || len > available / elem_size
                || (count.is_none() && available % elem_size != 0)
            {
                return invalid_view(vm);
            }
            (buf_val, byte_off, len)
        }
        Some(src @ JsValue::Object(_)) if get_typed_array_info(src).is_some() => {
            let Some((source, start, bytes, ty)) = get_typed_array_info(src) else {
                return JsValue::Undefined;
            };
            if kind.is_bigint() != ty.is_bigint() {
                return mixed_content(vm);
            }
            let len = bytes / ty.bytes_per_element();
            let Some(size) = len.checked_mul(elem_size) else {
                return invalid_view(vm);
            };
            let buf = create_arraybuffer(vm, size);
            if let Some(target) = get_buffer(&buf) {
                copy_elements(
                    &mut target.borrow_mut(),
                    kind,
                    &source.borrow()[start..start + bytes],
                    ty,
                );
            }
            (buf, 0, len)
        }
        Some(JsValue::Array(arr)) => {
            // new Uint8Array([1, 2, 3])
            let dense = arr.borrow().to_dense_vec();
            let len = dense.len();
            let buf = create_arraybuffer(vm, len * elem_size);
            if let Some(buf_rc) = get_buffer(&buf) {
                for (i, el) in dense.iter().enumerate() {
                    if !store_element(vm, &buf_rc, i * elem_size, kind, el) {
                        return JsValue::Undefined;
                    }
                }
            }
            (buf, 0, len)
        }
        Some(list @ (JsValue::Object(_) | JsValue::Function(_))) => {
            // Any iterable or list with a length.
            let values = super::native_array::array_from(vm, &[list.clone()]);
            if vm.pending_exception.is_some() || vm.last_exception.is_some() {
                return JsValue::Undefined;
            }
            return create_typed_array(vm, kind, &[values]);
        }
        Some(value) if !matches!(value, JsValue::Undefined) => {
            let length = to_integer_or_zero(value.to_number());
            return create_typed_array(vm, kind, &[JsValue::Number(length)]);
        }
        _ => {
            // new Uint8Array() — empty
            let buf = create_arraybuffer(vm, 0);
            (buf, 0, 0)
        }
    };

    let byte_length = length * elem_size;
    let mut obj = JsObject::with_tag(TYPED_ARRAY_TAG);
    obj.prototype = match vm.get_global(kind.name()) {
        JsValue::Function(f) => f.borrow().prototype.clone(),
        _ => Some(vm.typed_array_proto.clone()),
    };
    obj.buffer_data = get_buffer(&buf_val);
    obj.view = Some(Box::new(View { offset: byte_offset, length: byte_length, kind }));
    obj.set_hidden(String::from("length"), JsValue::Number(length as f64));
    obj.set_hidden(String::from("byteLength"),
        JsValue::Number(byte_length as f64),
    );
    obj.set_hidden(String::from("byteOffset"),
        JsValue::Number(byte_offset as f64),
    );
    obj.set_hidden(String::from("buffer"), buf_val.clone());
    obj.set_hidden(
        String::from("BYTES_PER_ELEMENT"),
        JsValue::Number(elem_size as f64),
    );

    let view = JsValue::Object(Rc::new(RefCell::new(obj)));
    super::linear_memory::note(vm, &buf_val, &view);
    view
}

// ── Constructors ──

fn make_ctor(kind: TypedArrayKind) -> fn(&mut Vm, &[JsValue]) -> JsValue {
    match kind {
        TypedArrayKind::Int8 => ctor_int8array,
        TypedArrayKind::Uint8 => ctor_uint8array,
        TypedArrayKind::Uint8Clamped => ctor_uint8clampedarray,
        TypedArrayKind::Int16 => ctor_int16array,
        TypedArrayKind::Uint16 => ctor_uint16array,
        TypedArrayKind::Int32 => ctor_int32array,
        TypedArrayKind::Uint32 => ctor_uint32array,
        TypedArrayKind::Float32 => ctor_float32array,
        TypedArrayKind::Float64 => ctor_float64array,
        TypedArrayKind::BigInt64 => ctor_bigint64array,
        TypedArrayKind::BigUint64 => ctor_biguint64array,
    }
}

pub fn ctor_arraybuffer(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::numbers(vm, args, &[0]) else { return JsValue::Undefined };
    let len = args.first().map(|v| v.to_number()).unwrap_or(0.0);
    if len <= -1.0 {
        return invalid_view(vm);
    }
    create_arraybuffer(vm, len as usize)
}

pub fn ctor_int8array(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    create_typed_array(vm, TypedArrayKind::Int8, args)
}
pub fn ctor_uint8array(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    create_typed_array(vm, TypedArrayKind::Uint8, args)
}
pub fn ctor_uint8clampedarray(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    create_typed_array(vm, TypedArrayKind::Uint8Clamped, args)
}
pub fn ctor_int16array(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    create_typed_array(vm, TypedArrayKind::Int16, args)
}
pub fn ctor_uint16array(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    create_typed_array(vm, TypedArrayKind::Uint16, args)
}
pub fn ctor_int32array(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    create_typed_array(vm, TypedArrayKind::Int32, args)
}
pub fn ctor_uint32array(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    create_typed_array(vm, TypedArrayKind::Uint32, args)
}
pub fn ctor_float32array(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    create_typed_array(vm, TypedArrayKind::Float32, args)
}
pub fn ctor_float64array(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    create_typed_array(vm, TypedArrayKind::Float64, args)
}

pub fn ctor_bigint64array(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    create_typed_array(vm, TypedArrayKind::BigInt64, args)
}
pub fn ctor_biguint64array(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    create_typed_array(vm, TypedArrayKind::BigUint64, args)
}

pub fn ctor_dataview(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::numbers(vm, args, &[1, 2]) else { return JsValue::Undefined };
    let buf_val = args.first().cloned().unwrap_or(JsValue::Undefined);
    let Some(data) = get_buffer(&buf_val) else {
        let error = vm.make_type_error("DataView needs an ArrayBuffer");
        vm.throw_native(error);
        return JsValue::Undefined;
    };
    let offset = args.get(1).map(|v| v.to_number()).unwrap_or(0.0);
    let byte_offset = offset as usize;
    let Some(available) = data.borrow().len().checked_sub(byte_offset) else {
        return invalid_view(vm);
    };
    let length = args
        .get(2)
        .filter(|v| !matches!(v, JsValue::Undefined))
        .map(|v| v.to_number())
        .unwrap_or(available as f64);
    let byte_length = length as usize;
    if offset <= -1.0 || length <= -1.0 || byte_length > available {
        return invalid_view(vm);
    }

    let mut obj = JsObject::with_tag(DATAVIEW_TAG);
    obj.prototype = match vm.get_global("DataView") {
        JsValue::Function(f) => f.borrow().prototype.clone(),
        _ => Some(vm.object_proto.clone()),
    };
    obj.set_hidden(BYTE_OFF_KEY.into(), JsValue::Number(byte_offset as f64));
    obj.set_hidden(BYTE_LEN_KEY.into(), JsValue::Number(byte_length as f64));
    obj.buffer_data = get_buffer(&buf_val);
    obj.set_hidden(String::from("byteOffset"),
        JsValue::Number(byte_offset as f64),
    );
    obj.set_hidden(String::from("byteLength"),
        JsValue::Number(byte_length as f64),
    );
    obj.set_hidden(String::from("buffer"), buf_val.clone());

    let view = JsValue::Object(Rc::new(RefCell::new(obj)));
    super::linear_memory::note(vm, &buf_val, &view);
    view
}

// ── TypedArray.prototype methods ──

fn invalid_view(vm: &mut Vm) -> JsValue {
    let err = vm.make_range_error("Invalid typed array range");
    vm.throw_native(err);
    JsValue::Undefined
}

fn mixed_content(vm: &mut Vm) -> JsValue {
    vm.throw_native(vm.make_type_error("Cannot mix BigInt and other types, use explicit conversions"));
    JsValue::Undefined
}

/// Copy equal kinds verbatim (including NaN payloads), otherwise convert
/// the values one by one according to the destination element type.
fn copy_elements(dst: &mut [u8], kind: TypedArrayKind, src: &[u8], source_kind: TypedArrayKind) {
    if kind == source_kind || kind.is_bigint() && source_kind.is_bigint() {
        dst[..src.len()].copy_from_slice(src);
    } else {
        for (i, element) in src
            .chunks_exact(source_kind.bytes_per_element())
            .enumerate()
        {
            write_element(
                dst,
                i * kind.bytes_per_element(),
                kind,
                read_element(element, 0, source_kind),
            );
        }
    }
}

pub fn typed_array_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::numbers(vm, args, &[1]) else { return JsValue::Undefined };
    let Some((buf, start, bytes, kind)) = get_typed_array_info(&vm.current_this) else {
        return JsValue::Undefined;
    };
    let offset = args.get(1).map(|v| v.to_number()).unwrap_or(0.0);
    let stride = kind.bytes_per_element();
    let capacity = bytes / stride;
    if offset <= -1.0 || offset as usize > capacity {
        return invalid_view(vm);
    }
    let remaining = capacity - offset as usize;
    let pos = start + offset as usize * stride;
    if let Some((src, off, len, ty)) = args.first().and_then(get_typed_array_info) {
        if kind.is_bigint() != ty.is_bigint() {
            return mixed_content(vm);
        }
        if len / ty.bytes_per_element() > remaining {
            return invalid_view(vm);
        }
        if Rc::ptr_eq(&src, &buf) {
            if kind == ty {
                buf.borrow_mut().copy_within(off..off + len, pos);
            } else {
                let snapshot = src.borrow()[off..off + len].to_vec();
                copy_elements(&mut buf.borrow_mut()[pos..], kind, &snapshot, ty);
            }
        } else {
            copy_elements(
                &mut buf.borrow_mut()[pos..],
                kind,
                &src.borrow()[off..off + len],
                ty,
            );
        }
    } else if let Some(JsValue::Array(src)) = args.first() {
        let dense = src.borrow().to_dense_vec();
        if dense.len() > remaining {
            return invalid_view(vm);
        }
        for (i, el) in dense.iter().enumerate() {
            if !store_element(vm, &buf, pos + i * stride, kind, el) {
                break;
            }
        }
    }
    JsValue::Undefined
}

/// Construct a typed view from an iterable or array-like value. Reuse
/// Array.from's iterator handling and map each input before coercion.
pub(super) fn typed_array_from(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let receiver = vm.current_this.clone();
    let kind = TypedArrayKind::ALL.map(TypedArrayKind::from_u8)
        .find(|kind| vm.get_global(kind.name()).strict_eq(&receiver));
    let Some(kind) = kind else {
        vm.throw_native(vm.make_type_error("TypedArray.from called on incompatible receiver"));
        return JsValue::Undefined;
    };
    if args.first().is_none_or(JsValue::is_nullish)
        || args.get(1).is_some_and(|arg| !arg.is_undefined() && !arg.is_function()) {
        vm.throw_native(vm.make_type_error("Invalid arguments to TypedArray.from"));
        return JsValue::Undefined;
    }
    let Some(values) = super::native_array::list_from(vm, args) else { return JsValue::Undefined };
    create_typed_array(vm, kind, &[JsValue::new_array(values)])
}

pub(super) fn typed_array_filter(vm:&mut Vm, args:&[JsValue])->JsValue {
    let Some((_,_,_,kind)) = get_typed_array_info(&vm.current_this) else {
        vm.throw_native(vm.make_type_error("filter called on incompatible receiver"));
        return JsValue::Undefined;
    };
    let result = super::native_array::array_filter(vm,args);
    if vm.pending_exception.is_some() {return JsValue::Undefined;}
    create_typed_array(vm,kind,&[result])
}

pub(super) fn typed_array_map(vm:&mut Vm, args:&[JsValue])->JsValue {
    let Some((_,_,_,kind)) = get_typed_array_info(&vm.current_this) else {
        vm.throw_native(vm.make_type_error("map called on incompatible receiver"));
        return JsValue::Undefined;
    };
    let result = super::native_array::array_map(vm,args);
    if vm.pending_exception.is_some() {return JsValue::Undefined;}
    create_typed_array(vm,kind,&[result])
}

/// Snapshot values before invoking JS, so the comparator can inspect or
/// mutate another view of the same buffer without a RefCell borrow conflict.
pub(super) fn typed_array_sort(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = vm.current_this.clone();
    let Some((buffer, start, bytes, kind)) = get_typed_array_info(&target) else {
        vm.throw_native(vm.make_type_error("sort called on incompatible receiver"));
        return JsValue::Undefined;
    };
    let stride = kind.bytes_per_element();
    let mut values: Vec<_> = {
        let data = buffer.borrow();
        (0..bytes / stride).map(|i| load_element(&data, start+i*stride, kind)).collect()
    };
    match args.first() {
        Some(cmp) if cmp.is_function() => {
            super::native_array::sort_values_with_compare(vm, &mut values, cmp);
            if vm.pending_exception.is_some() {return JsValue::Undefined;}
        }
        Some(JsValue::Undefined) | None if kind.is_bigint() => {
            let mut data = buffer.borrow_mut();
            let view = &mut data[start..start + bytes];
            let mut words: Vec<u64> = view.chunks_exact(8).map(word).collect();
            match kind {
                TypedArrayKind::BigInt64 => words.sort_unstable_by_key(|&word| word as i64),
                _ => words.sort_unstable(),
            }
            for (slot, word) in view.chunks_exact_mut(8).zip(words) {
                slot.copy_from_slice(&word.to_le_bytes());
            }
            drop(data);
            return target;
        }
        Some(JsValue::Undefined) | None => values.sort_by(|a,b| {
            let (a,b) = (a.to_number(), b.to_number());
            match (a.is_nan(),b.is_nan()) {
                (false,false) => a.total_cmp(&b),
                (left,right) => left.cmp(&right),
            }
        }),
        _ => {
            vm.throw_native(vm.make_type_error("TypedArray comparator must be callable"));
            return JsValue::Undefined;
        }
    }
    for (i, value) in values.iter().enumerate() {
        store_element(vm, &buffer, start + i * stride, kind, value);
    }
    target
}

/// `TypedArray.prototype.subarray(begin, end?)`
pub fn typed_array_subarray(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::numbers(vm, args, &[0, 1]) else { return JsValue::Undefined };
    let this = vm.current_this.clone();
    let (buf, byte_off, byte_len, kind) = match get_typed_array_info(&this) {
        Some(info) => info,
        None => return JsValue::Undefined,
    };
    let elem_size = kind.bytes_per_element();
    let length = byte_len / elem_size;
    let begin = args
        .first()
        .map(|v| {
            let n = v.to_number() as i64;
            if n < 0 {
                (length as i64 + n).max(0) as usize
            } else {
                (n as usize).min(length)
            }
        })
        .unwrap_or(0);
    let end = args
        .get(1)
        .filter(|v| !v.is_undefined())
        .map(|v| {
            let n = v.to_number() as i64;
            if n < 0 {
                (length as i64 + n).max(0) as usize
            } else {
                (n as usize).min(length)
            }
        })
        .unwrap_or(length);

    let new_offset = byte_off + begin * elem_size;
    let new_len = if end > begin { end - begin } else { 0 };
    let new_byte_len = new_len * elem_size;

    let mut obj = JsObject::with_tag(TYPED_ARRAY_TAG);
    obj.prototype = match vm.get_global(kind.name()) {
        JsValue::Function(f) => f.borrow().prototype.clone(),
        _ => Some(vm.typed_array_proto.clone()),
    };
    obj.buffer_data = Some(buf);
    obj.set_hidden(String::from("buffer"), this.get_property("buffer"));
    obj.set_hidden(
        String::from("BYTES_PER_ELEMENT"),
        JsValue::Number(elem_size as f64),
    );
    obj.view = Some(Box::new(View { offset: new_offset, length: new_byte_len, kind }));
    obj.set_hidden(String::from("length"), JsValue::Number(new_len as f64));
    obj.set_hidden(String::from("byteLength"),
        JsValue::Number(new_byte_len as f64),
    );
    obj.set_hidden(String::from("byteOffset"),
        JsValue::Number(new_offset as f64),
    );

    let view = JsValue::Object(Rc::new(RefCell::new(obj)));
    super::linear_memory::note(vm, &this.get_property("buffer"), &view);
    view
}

/// `TypedArray.prototype.slice(begin, end?)`
pub fn typed_array_slice(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::numbers(vm, args, &[0, 1]) else { return JsValue::Undefined };
    let this = vm.current_this.clone();
    let (buf, byte_off, byte_len, kind) = match get_typed_array_info(&this) {
        Some(info) => info,
        None => return JsValue::Undefined,
    };
    let elem_size = kind.bytes_per_element();
    let length = byte_len / elem_size;
    let begin = args
        .first()
        .map(|v| {
            let n = v.to_number() as i64;
            if n < 0 {
                (length as i64 + n).max(0) as usize
            } else {
                (n as usize).min(length)
            }
        })
        .unwrap_or(0);
    let end = args
        .get(1)
        .filter(|v| !v.is_undefined())
        .map(|v| {
            let n = v.to_number() as i64;
            if n < 0 {
                (length as i64 + n).max(0) as usize
            } else {
                (n as usize).min(length)
            }
        })
        .unwrap_or(length);

    let new_len = if end > begin { end - begin } else { 0 };
    let new_buf = create_arraybuffer(vm, new_len * elem_size);
    if let Some(new_buf_rc) = get_buffer(&new_buf) {
        let src = buf.borrow();
        let mut dst = new_buf_rc.borrow_mut();
        for i in 0..new_len {
            let src_off = byte_off + (begin + i) * elem_size;
            let dst_off = i * elem_size;
            if src_off + elem_size <= src.len() && dst_off + elem_size <= dst.len() {
                dst[dst_off..dst_off + elem_size]
                    .copy_from_slice(&src[src_off..src_off + elem_size]);
            }
        }
    }

    create_typed_array(vm, kind, &[new_buf])
}

/// A relative position argument, counted from the end when negative.
fn position(vm: &mut Vm, args: &[JsValue], at: usize, length: usize, missing: usize) -> usize {
    match args.get(at) {
        None | Some(JsValue::Undefined) => missing,
        Some(value) => {
            let value = to_integer_or_zero(super::native_array::to_number_vm(vm, value));
            if value < 0.0 { (length as f64 + value).max(0.0) as usize } else { value.min(length as f64) as usize }
        }
    }
}

/// The receiver, or a pending TypeError.
fn receiver(vm: &mut Vm) -> Option<(JsValue, Rc<RefCell<Vec<u8>>>, usize, usize, TypedArrayKind)> {
    let this = vm.current_this.clone();
    match get_typed_array_info(&this) {
        Some((data, start, bytes, kind)) => Some((this, data, start, bytes, kind)),
        None => {
            vm.throw_native(vm.make_type_error("TypedArray method called on incompatible receiver"));
            None
        }
    }
}

/// `TypedArray.prototype.fill(value, start?, end?)`
pub fn typed_array_fill(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some((this, data, offset, bytes, kind)) = receiver(vm) else { return JsValue::Undefined };
    let size = kind.bytes_per_element();
    let length = bytes / size;
    // One converted element is the pattern for all others.
    let pattern = RefCell::new(alloc::vec![0; size]);
    if !store_element(vm, &pattern, 0, kind, args.first().unwrap_or(&JsValue::Undefined)) {
        return JsValue::Undefined;
    }
    let start = position(vm, args, 1, length, 0);
    let end = position(vm, args, 2, length, length);
    if vm.pending_exception.is_some() { return JsValue::Undefined; }
    if start < end {
        let mut data = data.borrow_mut();
        let pattern = pattern.borrow();
        for element in data[offset + start * size..offset + end * size].chunks_exact_mut(size) {
            element.copy_from_slice(&pattern);
        }
    }
    this
}

/// `TypedArray.prototype.reverse()`
pub(super) fn typed_array_reverse(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let Some((this, data, start, bytes, kind)) = receiver(vm) else { return JsValue::Undefined };
    let mut data = data.borrow_mut();
    let view = &mut data[start..start + bytes];
    view.reverse();
    view.chunks_exact_mut(kind.bytes_per_element()).for_each(|element| element.reverse());
    this
}

/// `TypedArray.prototype.copyWithin(target, start, end?)`
pub(super) fn typed_array_copy_within(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some((this, data, offset, bytes, kind)) = receiver(vm) else { return JsValue::Undefined };
    let size = kind.bytes_per_element();
    let length = bytes / size;
    let target = position(vm, args, 0, length, 0);
    let start = position(vm, args, 1, length, 0);
    let end = position(vm, args, 2, length, length);
    if vm.pending_exception.is_some() { return JsValue::Undefined; }
    let count = end.saturating_sub(start).min(length - target);
    let from = offset + start * size;
    data.borrow_mut().copy_within(from..from + count * size, offset + target * size);
    this
}

/// Runs a method that changes its receiver on a copy.
fn on_copy(vm: &mut Vm, args: &[JsValue], method: fn(&mut Vm, &[JsValue]) -> JsValue) -> JsValue {
    let Some((this, _, _, _, kind)) = receiver(vm) else { return JsValue::Undefined };
    let copy = create_typed_array(vm, kind, &[this.clone()]);
    vm.current_this = copy;
    let result = method(vm, args);
    vm.current_this = this;
    result
}

pub(super) fn typed_array_to_reversed(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    on_copy(vm, args, typed_array_reverse)
}

pub(super) fn typed_array_to_sorted(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    on_copy(vm, args, typed_array_sort)
}

/// `TypedArray.prototype.with(index, value)`
pub(super) fn typed_array_with(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some((this, _, _, bytes, kind)) = receiver(vm) else { return JsValue::Undefined };
    let size = kind.bytes_per_element();
    let index = to_integer_or_zero(super::native_array::to_number_vm(vm, args.first().unwrap_or(&JsValue::Undefined)));
    let index = if index < 0.0 { (bytes / size) as f64 + index } else { index };
    let element = RefCell::new(alloc::vec![0; size]);
    if !store_element(vm, &element, 0, kind, args.get(1).unwrap_or(&JsValue::Undefined)) { return JsValue::Undefined; }
    if index < 0.0 || index >= (bytes / size) as f64 {
        return invalid_view(vm);
    }
    let copy = create_typed_array(vm, kind, &[this]);
    if let Some((data, start, _, _)) = get_typed_array_info(&copy) {
        let at = start + index as usize * size;
        data.borrow_mut()[at..at + size].copy_from_slice(&element.borrow());
    }
    copy
}

/// `TypedArray.prototype.indexOf(value, fromIndex?)`
pub fn typed_array_index_of(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let (buf, byte_off, byte_len, kind) = match get_typed_array_info(&this) {
        Some(info) => info,
        None => return JsValue::Number(-1.0),
    };
    let elem_size = kind.bytes_per_element();
    let length = byte_len / elem_size;
    let Some(search) = args.first() else { return JsValue::Number(-1.0) };
    let Some(args) = &super::native_string::numbers(vm, args, &[1]) else { return JsValue::Undefined };
    let from = args.get(1).map(|v| super::native_array::resolve_index(v.to_number(), length)).unwrap_or(0);

    let b = buf.borrow();
    for i in from..length {
        if load_element(&b, byte_off + i * elem_size, kind).strict_eq(search) {
            return JsValue::Number(i as f64);
        }
    }
    JsValue::Number(-1.0)
}

/// `TypedArray.prototype.forEach(callback)`
pub fn typed_array_for_each(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let (buf, byte_off, byte_len, kind) = match get_typed_array_info(&this) {
        Some(info) => info,
        None => return JsValue::Undefined,
    };
    let elem_size = kind.bytes_per_element();
    let length = byte_len / elem_size;

    for i in 0..length {
        let v = {
            let b = buf.borrow();
            load_element(&b, byte_off + i * elem_size, kind)
        };
        vm.call_value(
            &callback,
            &[v, JsValue::Number(i as f64), this.clone()],
            args.get(1).cloned().unwrap_or(JsValue::Undefined),
        );
        if vm.pending_exception.is_some() {
            break;
        }
    }
    JsValue::Undefined
}

// ── DataView methods ──

pub(super) fn install_dataview(vm: &mut Vm) {
    use super::{native_ctor_fn, native_fn_with_length};
    let ctor = native_ctor_fn("DataView", ctor_dataview);
    if let JsValue::Object(proto) = vm.get_property_with_proto(&ctor, "prototype") {
        let mut proto = proto.borrow_mut();
        proto.prototype = Some(vm.object_proto.clone());
        proto.set_hidden("constructor".into(), ctor.clone());
        macro_rules! methods {
            ($kind:ident) => {{
                let get = concat!("get", stringify!($kind));
                let set = concat!("set", stringify!($kind));
                proto.set_hidden(
                    get.into(),
                    native_fn_with_length(
                        get,
                        |vm, args| view_access(vm, args, TypedArrayKind::$kind, false),
                        1,
                    ),
                );
                proto.set_hidden(
                    set.into(),
                    native_fn_with_length(
                        set,
                        |vm, args| view_access(vm, args, TypedArrayKind::$kind, true),
                        2,
                    ),
                );
            }};
        }
        methods!(Int8);
        methods!(Uint8);
        methods!(Int16);
        methods!(Uint16);
        methods!(Int32);
        methods!(Uint32);
        methods!(Float32);
        methods!(Float64);
        for (get, set, read, write) in [
            ("getBigInt64", "setBigInt64", view_get_i64 as fn(&mut Vm, &[JsValue]) -> JsValue, view_set_u64 as fn(&mut Vm, &[JsValue]) -> JsValue),
            ("getBigUint64", "setBigUint64", view_get_u64, view_set_u64),
            ("getFloat16", "setFloat16", view_get_f16, view_set_f16),
        ] {
            proto.set_hidden(get.into(), native_fn_with_length(get, read, 1));
            proto.set_hidden(set.into(), native_fn_with_length(set, write, 2));
        }
    }
    vm.set_global("DataView", ctor);
}

/// Return the checked byte window, independent of script-visible properties.
pub fn data_view_info(value: &JsValue) -> Option<(Rc<RefCell<Vec<u8>>>, usize, usize)> {
    let JsValue::Object(receiver) = value else { return None };
    let obj = receiver.borrow();
    if obj.internal_tag.as_deref() != Some(DATAVIEW_TAG) {
        return None;
    }
    let data = obj.buffer_data.clone()?;
    let base = obj.get(BYTE_OFF_KEY).to_number() as usize;
    let size = obj.get(BYTE_LEN_KEY).to_number() as usize;
    if base.checked_add(size)? > data.borrow().len() {
        return None;
    }
    Some((data, base, size))
}

fn view_access(vm: &mut Vm, args: &[JsValue], kind: TypedArrayKind, write: bool) -> JsValue {
    let Some(args) = &super::native_string::numbers(vm, args, if write { &[0, 1] } else { &[0] }) else { return JsValue::Undefined };
    let bad_receiver = |vm: &mut Vm| {
        let error = vm.make_type_error("DataView method called on incompatible receiver");
        vm.throw_native(error);
        JsValue::Undefined
    };
    let Some((data, base, size)) = data_view_info(&vm.current_this) else {
        return bad_receiver(vm);
    };
    let offset = args.first().map_or(0.0, JsValue::to_number);
    let width = kind.bytes_per_element();
    let index = offset as usize;
    if offset <= -1.0
        || index.checked_add(width).is_none_or(|end| end > size)
    {
        return invalid_view(vm);
    }
    let le = args
        .get(if write { 2 } else { 1 })
        .is_some_and(JsValue::to_boolean);
    let mut bytes = [0; 8];
    let slice = &mut bytes[..width];
    let range = base + index..base + index + width;
    if write {
        let value = args.get(1).map_or(f64::NAN, JsValue::to_number);
        write_element(slice, 0, kind, value);
        if !le {
            slice.reverse();
        }
        data.borrow_mut()[range].copy_from_slice(slice);
        JsValue::Undefined
    } else {
        slice.copy_from_slice(&data.borrow()[range]);
        if !le {
            slice.reverse();
        }
        JsValue::Number(read_element(slice, 0, kind))
    }
}

/// Bytes that an access to `N` bytes of the view covers.
fn view_bytes<const N: usize>(vm: &mut Vm, args: &[JsValue]) -> Option<(Rc<RefCell<Vec<u8>>>, usize)> {
    let Some((data, base, size)) = data_view_info(&vm.current_this) else {
        let error = vm.make_type_error("DataView method called on incompatible receiver");
        vm.throw_native(error);
        return None;
    };
    let offset = super::native_array::to_number_vm(vm, args.first().unwrap_or(&JsValue::Undefined));
    if vm.pending_exception.is_some() {
        return None;
    }
    let index = offset as usize;
    if offset <= -1.0 || index.checked_add(N).is_none_or(|end| end > size) {
        invalid_view(vm);
        return None;
    }
    Some((data, base + index))
}

/// The bytes at the requested offset, the least significant one first.
fn view_read<const N: usize>(vm: &mut Vm, args: &[JsValue]) -> Option<[u8; N]> {
    let (data, at) = view_bytes::<N>(vm, args)?;
    let mut bytes = [0; N];
    bytes.copy_from_slice(&data.borrow()[at..at + N]);
    if !args.get(1).is_some_and(JsValue::to_boolean) {
        bytes.reverse();
    }
    Some(bytes)
}

fn view_write<const N: usize>(vm: &mut Vm, args: &[JsValue], mut bytes: [u8; N]) -> JsValue {
    if !args.get(2).is_some_and(JsValue::to_boolean) {
        bytes.reverse();
    }
    if let Some((data, at)) = view_bytes::<N>(vm, args) {
        data.borrow_mut()[at..at + N].copy_from_slice(&bytes);
    }
    JsValue::Undefined
}

fn bigint(negative: bool, magnitude: u64) -> JsValue {
    let mut digits = alloc::vec![magnitude as u32, (magnitude >> 32) as u32];
    while digits.last() == Some(&0) {
        digits.pop();
    }
    JsValue::BigInt(JsBigInt { negative, digits }.into())
}

fn view_get_i64(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    view_read(vm, args).map(i64::from_le_bytes).map_or(JsValue::Undefined, |n| bigint(n < 0, n.unsigned_abs()))
}

fn view_get_u64(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    view_read(vm, args).map(u64::from_le_bytes).map_or(JsValue::Undefined, |n| bigint(false, n))
}

/// Signed and unsigned values have the same 64 bits.
fn view_set_u64(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = args.get(1).unwrap_or(&JsValue::Undefined);
    let Some(value) = super::native_bigint::to_bigint(vm, value) else { return JsValue::Undefined };
    view_write(vm, args, low_word(&value).to_le_bytes())
}

/// The value modulo 2^64, in two's complement.
fn low_word(value: &JsBigInt) -> u64 {
    let digit = |at: usize| value.digits.get(at).copied().unwrap_or(0) as u64;
    let bits = digit(0) | digit(1) << 32;
    if value.negative { bits.wrapping_neg() } else { bits }
}

fn power_of_two(exponent: i64) -> f64 {
    f64::from_bits(((exponent + 1023) as u64) << 52)
}

fn half_to_number(bits: u16) -> f64 {
    let (exponent, fraction) = ((bits >> 10 & 31) as i64, (bits & 1023) as f64);
    let value = match exponent {
        0 => fraction * power_of_two(-24),
        31 if fraction == 0.0 => f64::INFINITY,
        31 => f64::NAN,
        _ => (1024.0 + fraction) * power_of_two(exponent - 25),
    };
    if bits >> 15 == 1 { -value } else { value }
}

/// Round to the nearest half precision number, ties to the even one.
fn number_to_half(value: f64) -> u16 {
    let sign = ((value.to_bits() >> 63) as u16) << 15;
    let size = f64::from_bits(value.to_bits() & (u64::MAX >> 1));
    let round = |scaled: f64| {
        let whole = scaled as u32;
        let rest = scaled - whole as f64;
        whole + u32::from(rest > 0.5 || rest == 0.5 && whole % 2 == 1)
    };
    sign | if value.is_nan() {
        0x7e00
    } else if size >= 65520.0 {
        0x7c00
    } else if size < power_of_two(-14) {
        round(size * power_of_two(24)) as u16
    } else {
        let exponent = (size.to_bits() >> 52) as i64 - 1023;
        (((exponent + 14) as u32) * 1024 + round(size * power_of_two(10 - exponent))) as u16
    }
}

fn view_get_f16(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    view_read(vm, args).map_or(JsValue::Undefined, |bytes| JsValue::Number(half_to_number(u16::from_le_bytes(bytes))))
}

fn view_set_f16(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = super::native_array::to_number_vm(vm, args.get(1).unwrap_or(&JsValue::Undefined));
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    view_write(vm, args, number_to_half(value).to_le_bytes())
}

/// The `ArrayBuffer` constructor with its prototype.
pub fn install_arraybuffer(vm: &mut Vm) {
    let ctor = super::native_ctor_fn_with_length("ArrayBuffer", ctor_arraybuffer, 1);
    let proto = vm.array_buffer_proto.clone();
    ctor.set_property("prototype".into(), JsValue::Object(proto.clone()));
    ctor.set_hidden_property("isView".into(), super::native_fn("isView", |_, args| {
        JsValue::Bool(args.first().is_some_and(|view| match view {
            JsValue::Object(obj) => {
                let obj = obj.borrow();
                obj.buffer_data.is_some() && obj.internal_tag.as_deref() != Some(ARRAYBUFFER_TAG)
            }
            _ => false,
        }))
    }));
    {
        let mut proto = proto.borrow_mut();
        proto.prototype = Some(vm.object_proto.clone());
        proto.set_hidden("constructor".into(), ctor.clone());
        proto.set_hidden("slice".into(), super::native_fn_with_length("slice", arraybuffer_slice, 2));
        proto.set_hidden("transfer".into(), super::native_fn_with_length("transfer", arraybuffer_transfer, 0));
        proto.set_hidden("transferToFixedLength".into(), super::native_fn_with_length("transferToFixedLength", arraybuffer_transfer, 0));
        for (name, get) in [("detached", detached as fn(&mut Vm, &[JsValue]) -> JsValue), ("resizable", |_, _| JsValue::Bool(false))] {
            let mut property = crate::value::Property::accessor(Some(super::native_fn(name, get)), None);
            property.enumerable = false;
            proto.properties.insert(name.into(), property);
        }
        proto.invalidate_shape();
        proto.properties.insert(super::native_symbol::WELL_KNOWN_TO_STRING_TAG.into(), crate::value::Property::class_name("ArrayBuffer"));
    }
    vm.set_global("ArrayBuffer", ctor);
}

// ── ArrayBuffer.prototype.transfer ──

/// Marks buffers whose bytes moved on.
pub(super) const DETACHED: &str = "\0detached";

fn detached(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    JsValue::Bool(vm.current_this.get_property(DETACHED).to_boolean())
}

/// The bytes go to a new buffer, which may be longer or shorter, and the old
/// one is empty. Its views keep the old bytes: a view relies on its range.
fn arraybuffer_transfer(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::numbers(vm, args, &[0]) else { return JsValue::Undefined };
    let this = vm.current_this.clone();
    let Some(source) = get_buffer(&this).filter(|_| {
        !this.get_property(DETACHED).to_boolean() && !super::linear_memory::is_memory(&this)
    }) else {
        vm.throw_native(vm.make_type_error("ArrayBuffer.prototype.transfer requires an attached ArrayBuffer"));
        return JsValue::Undefined;
    };
    let len = args.first().filter(|v| !v.is_undefined()).map_or(source.borrow().len() as f64, |v| to_integer_or_zero(v.to_number()));
    if len < 0.0 || len > 9007199254740991.0 {
        return invalid_view(vm);
    }
    let len = len as usize;
    let made = create_arraybuffer(vm, 0);
    let Some(target) = get_buffer(&made) else { return made };
    let mut bytes = Vec::new();
    if bytes.try_reserve_exact(len).is_err() {
        return invalid_view(vm);
    }
    let kept = source.borrow().len().min(len);
    bytes.extend_from_slice(&source.borrow()[..kept]);
    bytes.resize(len, 0);
    *target.borrow_mut() = bytes;
    made.set_hidden_property("byteLength".into(), JsValue::Number(len as f64));
    if let JsValue::Object(old) = &this {
        old.borrow_mut().buffer_data = Some(Rc::new(RefCell::new(Vec::new())));
    }
    this.set_hidden_property("byteLength".into(), JsValue::Number(0.0));
    this.set_hidden_property(DETACHED.into(), JsValue::Bool(true));
    made
}

/// Leaves a view of a detached buffer without elements.
pub(super) fn detach_view(object: &mut JsObject) {
    object.buffer_data = Some(Rc::default());
    if let Some(view) = &mut object.view {
        (view.offset, view.length) = (0, 0);
        object.set_hidden("length".into(), JsValue::Number(0.0));
    } else {
        object.set_hidden(BYTE_OFF_KEY.into(), JsValue::Number(0.0));
        object.set_hidden(BYTE_LEN_KEY.into(), JsValue::Number(0.0));
    }
    object.set_hidden("byteLength".into(), JsValue::Number(0.0));
    object.set_hidden("byteOffset".into(), JsValue::Number(0.0));
}

// ── ArrayBuffer.prototype.slice ──

pub fn arraybuffer_slice(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::numbers(vm, args, &[0, 1]) else { return JsValue::Undefined };
    let this = vm.current_this.clone();
    let Some(source) = get_buffer(&this) else {
        vm.throw_native(vm.make_type_error("ArrayBuffer.prototype.slice requires an ArrayBuffer"));
        return JsValue::Undefined;
    };
    let len = source.borrow().len();
    let at = |value: f64| if value < 0. { (len as f64 + value).max(0.) as usize } else { (value as usize).min(len) };
    let begin = args.first().map_or(0, |v| at(v.to_number()));
    let end = args.get(1).filter(|v| !v.is_undefined()).map_or(len, |v| at(v.to_number()));
    let new_len = end.saturating_sub(begin);

    // SpeciesConstructor (ECMAScript, 7.3.22).
    let ordinary = vm.get_global("ArrayBuffer");
    let ctor = vm.get_property_invoking_getter(&this, "constructor");
    let species = if ctor.is_undefined() || ctor.strict_eq(&ordinary) {
        JsValue::Undefined
    } else {
        vm.get_property_invoking_getter(&ctor, super::native_symbol::WELL_KNOWN_SPECIES)
    };
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    let result = if species.is_nullish() || species.strict_eq(&ordinary) {
        create_arraybuffer(vm, new_len)
    } else {
        let made = vm.construct_value(&species, &[JsValue::Number(new_len as f64)], &species);
        if vm.pending_exception.is_some() || vm.last_exception.is_some() {
            return JsValue::Undefined;
        }
        made.unwrap_or(JsValue::Undefined)
    };
    let target = get_buffer(&result).filter(|target| !Rc::ptr_eq(target, &source) && target.borrow().len() >= new_len);
    let Some(target) = target else {
        vm.throw_native(vm.make_type_error("The species constructor returned an unusable ArrayBuffer"));
        return JsValue::Undefined;
    };
    target.borrow_mut()[..new_len].copy_from_slice(&source.borrow()[begin..begin + new_len]);
    result
}

/// Handle numeric index access on TypedArrays.
/// Called from the VM's `get_property_with_proto` for typed array objects.
#[inline]
pub fn typed_array_get_index(obj: &JsObject, index: usize) -> Option<JsValue> {
    let view = obj.view.as_deref()?;
    let buf = obj.buffer_data.as_ref()?.borrow();
    let pos = view.position(index, buf.len())?;
    Some(load_element(&buf, pos, view.kind))
}

/// Handle numeric index write on TypedArrays.
pub fn typed_array_set_index(obj: &JsObject, index: usize, val: &JsValue) -> bool {
    let Some(view) = obj.view.as_deref() else { return false };
    let Some(buf) = &obj.buffer_data else { return false };
    let mut buf = buf.borrow_mut();
    if let Some(pos) = view.position(index, buf.len()) {
        match val {
            JsValue::BigInt(value) if view.kind.is_bigint() => {
                buf[pos..pos + 8].copy_from_slice(&low_word(value).to_le_bytes());
            }
            _ => write_element(&mut buf, pos, view.kind, val.to_number()),
        }
    }
    // Even out-of-range numeric keys must not become ordinary properties.
    true
}

/// `[[Set]]` of an element with all conversions. None if this is no element
/// of a typed array, false leaves an exception pending.
pub(super) fn assign_element(vm: &mut Vm, object: &JsValue, key: &str, value: &JsValue) -> Option<bool> {
    let JsValue::Object(object) = object else { return None };
    let (view, buf) = {
        let object = object.borrow();
        (View::clone(object.view.as_deref()?), object.buffer_data.clone()?)
    };
    let index = super::try_parse_index(key)?;
    let size = buf.borrow().len();
    Some(match view.position(index, size) {
        Some(pos) => store_element(vm, &buf, pos, view.kind, value),
        // The value is converted even if there is no place for it.
        None => store_element(vm, &RefCell::new(alloc::vec![0; 8]), 0, view.kind, value),
    })
}

/// Store a number that needs no conversion by the page. False leaves
/// everything to the complete path.
#[inline]
pub(crate) fn store_number(obj: &JsObject, index: usize, value: &JsValue) -> bool {
    matches!(value, JsValue::Number(_))
        && obj.view.as_deref().is_some_and(|view| !view.kind.is_bigint())
        && typed_array_set_index(obj, index, value)
}

#[cfg(test)]
mod tests {
    #[test]
    fn typed_view_object_brands() {
        let tags = crate::JsEngine::new().eval(r#"
            const bytes = new Uint8Array(4);
            const tag = Function.call.bind(Object.prototype.toString);
            [tag(bytes), tag(bytes.subarray(1)), tag(new Float32Array(2)),
             tag(bytes.buffer), tag(new DataView(bytes.buffer)), tag({})].join('/');
        "#);
        assert_eq!(tags.to_js_string(),
            "[object Uint8Array]/[object Uint8Array]/[object Float32Array]/[object ArrayBuffer]/[object DataView]/[object Object]");
    }

    #[test]
    fn copied_terminal_rows_are_independent_and_subarrays_share_only_their_view() {
        let ok = crate::JsEngine::new().eval(
            r#"
            const row = new Uint32Array(240);
            row[0] = 4194387;
            const copy = new Uint32Array(row);
            const view = copy.subarray(0, 3);
            view.set([20, 21], 1);
            view[3] = 999;
            const converted = new Uint8Array(view);
            copy.set(view, 1);
            const saved = copy.slice(1, 4);
            copy[2] = 42;
            row[0] === 4194387 && copy.length === 240 &&
            view.buffer === copy.buffer && copy.buffer !== row.buffer &&
            view[3] === undefined && converted[0] === 83 &&
            copy[1] === 4194387 && copy[3] === 21 &&
            saved[0] === 4194387 && saved[1] === 20 && saved[2] === 21
        "#,
        );
        assert!(ok.to_boolean());
    }
}
