// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! ArrayBuffer, DataView, and TypedArray implementations.
//!
//! Provides: ArrayBuffer, DataView, Int8Array, Uint8Array, Uint8ClampedArray,
//! Int16Array, Uint16Array, Int32Array, Uint32Array, Float32Array, Float64Array.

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
const KIND_KEY: &str = "__kind__";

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
}

impl TypedArrayKind {
    pub fn bytes_per_element(self) -> usize {
        match self {
            Self::Int8 | Self::Uint8 | Self::Uint8Clamped => 1,
            Self::Int16 | Self::Uint16 => 2,
            Self::Int32 | Self::Uint32 | Self::Float32 => 4,
            Self::Float64 => 8,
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
        }
    }
    fn to_u8(self) -> u8 {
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
    obj.prototype = Some(vm.object_proto.clone());
    obj.buffer_data = Some(buf_rc);
    obj.set(
        String::from("byteLength"),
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
        if o.internal_tag.as_deref() != Some(TYPED_ARRAY_TAG) {
            return None;
        }
        let byte_offset = match o.get(BYTE_OFF_KEY) {
            JsValue::Number(n) => n as usize,
            _ => 0,
        };
        let byte_length = match o.get(BYTE_LEN_KEY) {
            JsValue::Number(n) => n as usize,
            _ => 0,
        };
        let kind = match o.get(KIND_KEY) {
            JsValue::Number(n) => TypedArrayKind::from_u8(n as u8),
            _ => TypedArrayKind::Uint8,
        };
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
    }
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
                let mut b = buf_rc.borrow_mut();
                for (i, el) in dense.iter().enumerate() {
                    write_element(&mut b, i * elem_size, kind, el.to_number());
                }
            }
            (buf, 0, len)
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
    obj.set_hidden(
        String::from(BYTE_OFF_KEY),
        JsValue::Number(byte_offset as f64),
    );
    obj.set_hidden(
        String::from(BYTE_LEN_KEY),
        JsValue::Number(byte_length as f64),
    );
    obj.set_hidden(String::from(KIND_KEY), JsValue::Number(kind.to_u8() as f64));
    obj.set(String::from("length"), JsValue::Number(length as f64));
    obj.set(
        String::from("byteLength"),
        JsValue::Number(byte_length as f64),
    );
    obj.set(
        String::from("byteOffset"),
        JsValue::Number(byte_offset as f64),
    );
    obj.set(String::from("buffer"), buf_val);
    obj.set_hidden(
        String::from("BYTES_PER_ELEMENT"),
        JsValue::Number(elem_size as f64),
    );

    JsValue::Object(Rc::new(RefCell::new(obj)))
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
    }
}

pub fn ctor_arraybuffer(vm: &mut Vm, args: &[JsValue]) -> JsValue {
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

pub fn ctor_dataview(vm: &mut Vm, args: &[JsValue]) -> JsValue {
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
    obj.prototype = Some(vm.object_proto.clone());
    obj.buffer_data = get_buffer(&buf_val);
    obj.set(
        String::from("byteOffset"),
        JsValue::Number(byte_offset as f64),
    );
    obj.set(
        String::from("byteLength"),
        JsValue::Number(byte_length as f64),
    );
    obj.set(String::from("buffer"), buf_val);

    JsValue::Object(Rc::new(RefCell::new(obj)))
}

// ── TypedArray.prototype methods ──

fn invalid_view(vm: &mut Vm) -> JsValue {
    let err = vm.make_range_error("Invalid typed array range");
    vm.throw_native(err);
    JsValue::Undefined
}

/// Copy equal kinds verbatim (including NaN payloads), otherwise convert
/// the values one by one according to the destination element type.
fn copy_elements(dst: &mut [u8], kind: TypedArrayKind, src: &[u8], source_kind: TypedArrayKind) {
    if kind == source_kind {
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
        let mut b = buf.borrow_mut();
        for (i, el) in dense.iter().enumerate() {
            write_element(&mut b, pos + i * stride, kind, el.to_number());
        }
    }
    JsValue::Undefined
}

/// Construct a typed view from an iterable or array-like value. Reuse
/// Array.from's iterator handling and map each input before coercion.
pub(super) fn typed_array_from(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let receiver = vm.current_this.clone();
    let kind = (0..=8).map(TypedArrayKind::from_u8)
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
    let source = super::native_array::array_from(vm, args);
    if vm.pending_exception.is_some() { return JsValue::Undefined; }
    create_typed_array(vm, kind, &[source])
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
        (0..bytes / stride).map(|i| JsValue::Number(read_element(&data, start+i*stride, kind))).collect()
    };
    match args.first() {
        Some(cmp) if cmp.is_function() => {
            super::native_array::sort_values_with_compare(vm, &mut values, cmp);
            if vm.pending_exception.is_some() {return JsValue::Undefined;}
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
    let mut data = buffer.borrow_mut();
    for (i, value) in values.iter().enumerate() {
        write_element(&mut data, start+i*stride, kind, value.to_number());
    }
    target
}

/// `TypedArray.prototype.subarray(begin, end?)`
pub fn typed_array_subarray(vm: &mut Vm, args: &[JsValue]) -> JsValue {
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
    obj.set(String::from("buffer"), this.get_property("buffer"));
    obj.set_hidden(
        String::from("BYTES_PER_ELEMENT"),
        JsValue::Number(elem_size as f64),
    );
    obj.set_hidden(
        String::from(BYTE_OFF_KEY),
        JsValue::Number(new_offset as f64),
    );
    obj.set_hidden(
        String::from(BYTE_LEN_KEY),
        JsValue::Number(new_byte_len as f64),
    );
    obj.set_hidden(String::from(KIND_KEY), JsValue::Number(kind.to_u8() as f64));
    obj.set(String::from("length"), JsValue::Number(new_len as f64));
    obj.set(
        String::from("byteLength"),
        JsValue::Number(new_byte_len as f64),
    );
    obj.set(
        String::from("byteOffset"),
        JsValue::Number(new_offset as f64),
    );

    JsValue::Object(Rc::new(RefCell::new(obj)))
}

/// `TypedArray.prototype.slice(begin, end?)`
pub fn typed_array_slice(vm: &mut Vm, args: &[JsValue]) -> JsValue {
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

/// `TypedArray.prototype.fill(value, start?, end?)`
pub fn typed_array_fill(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let (buf, byte_off, byte_len, kind) = match get_typed_array_info(&this) {
        Some(info) => info,
        None => return this,
    };
    let elem_size = kind.bytes_per_element();
    let length = byte_len / elem_size;
    let value = args.first().map(|v| v.to_number()).unwrap_or(0.0);
    let start = args
        .get(1)
        .map(|v| (v.to_number() as usize).min(length))
        .unwrap_or(0);
    let end = args
        .get(2)
        .map(|v| (v.to_number() as usize).min(length))
        .unwrap_or(length);

    let mut b = buf.borrow_mut();
    for i in start..end {
        write_element(&mut b, byte_off + i * elem_size, kind, value);
    }
    this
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
    let search = args.first().map(|v| v.to_number()).unwrap_or(f64::NAN);
    let from = args.get(1).map(|v| v.to_number() as usize).unwrap_or(0);

    let b = buf.borrow();
    for i in from..length {
        let v = read_element(&b, byte_off + i * elem_size, kind);
        if v == search {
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
            read_element(&b, byte_off + i * elem_size, kind)
        };
        vm.invoke_function(
            &callback,
            &[JsValue::Number(v), JsValue::Number(i as f64), this.clone()],
            this.clone(),
        );
    }
    JsValue::Undefined
}

// ── DataView methods ──

fn get_dataview_info(val: &JsValue) -> Option<(Rc<RefCell<Vec<u8>>>, usize, usize)> {
    if let JsValue::Object(obj) = val {
        let o = obj.borrow();
        if o.internal_tag.as_deref() != Some(DATAVIEW_TAG) {
            return None;
        }
        let byte_offset = match o.get("byteOffset") {
            JsValue::Number(n) => n as usize,
            _ => 0,
        };
        let buf = o.buffer_data.clone()?;
        let length = o.get("byteLength").to_number() as usize;
        if byte_offset.checked_add(length)? > buf.borrow().len() {
            return None;
        }
        Some((buf, byte_offset, length))
    } else {
        None
    }
}

pub fn dataview_get_int8(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let (buf, base, size) = match get_dataview_info(&this) {
        Some(i) => i,
        None => return JsValue::Undefined,
    };
    let offset = args.first().map(|v| v.to_number()).unwrap_or(0.0);
    let off = offset as usize;
    let b = buf.borrow();
    if offset > -1.0 && off.checked_add(1).is_some_and(|end| end <= size) {
        let pos = base + off;
        JsValue::Number(b[pos] as i8 as f64)
    } else {
        invalid_view(vm)
    }
}

pub fn dataview_get_uint8(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let (buf, base, size) = match get_dataview_info(&this) {
        Some(i) => i,
        None => return JsValue::Undefined,
    };
    let offset = args.first().map(|v| v.to_number()).unwrap_or(0.0);
    let off = offset as usize;
    let b = buf.borrow();
    if offset > -1.0 && off.checked_add(1).is_some_and(|end| end <= size) {
        let pos = base + off;
        JsValue::Number(b[pos] as f64)
    } else {
        invalid_view(vm)
    }
}

pub fn dataview_get_int16(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let (buf, base, size) = match get_dataview_info(&this) {
        Some(i) => i,
        None => return JsValue::Undefined,
    };
    let offset = args.first().map(|v| v.to_number()).unwrap_or(0.0);
    let off = offset as usize;
    let le = args.get(1).map(|v| v.to_boolean()).unwrap_or(false);
    let b = buf.borrow();
    if offset > -1.0 && off.checked_add(2).is_some_and(|end| end <= size) {
        let pos = base + off;
        let val = if le {
            i16::from_le_bytes([b[pos], b[pos + 1]])
        } else {
            i16::from_be_bytes([b[pos], b[pos + 1]])
        };
        JsValue::Number(val as f64)
    } else {
        invalid_view(vm)
    }
}

pub fn dataview_get_uint16(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let (buf, base, size) = match get_dataview_info(&this) {
        Some(i) => i,
        None => return JsValue::Undefined,
    };
    let offset = args.first().map(|v| v.to_number()).unwrap_or(0.0);
    let off = offset as usize;
    let le = args.get(1).map(|v| v.to_boolean()).unwrap_or(false);
    let b = buf.borrow();
    if offset > -1.0 && off.checked_add(2).is_some_and(|end| end <= size) {
        let pos = base + off;
        let val = if le {
            u16::from_le_bytes([b[pos], b[pos + 1]])
        } else {
            u16::from_be_bytes([b[pos], b[pos + 1]])
        };
        JsValue::Number(val as f64)
    } else {
        invalid_view(vm)
    }
}

pub fn dataview_get_int32(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let (buf, base, size) = match get_dataview_info(&this) {
        Some(i) => i,
        None => return JsValue::Undefined,
    };
    let offset = args.first().map(|v| v.to_number()).unwrap_or(0.0);
    let off = offset as usize;
    let le = args.get(1).map(|v| v.to_boolean()).unwrap_or(false);
    let b = buf.borrow();
    if offset > -1.0 && off.checked_add(4).is_some_and(|end| end <= size) {
        let pos = base + off;
        let val = if le {
            i32::from_le_bytes([b[pos], b[pos + 1], b[pos + 2], b[pos + 3]])
        } else {
            i32::from_be_bytes([b[pos], b[pos + 1], b[pos + 2], b[pos + 3]])
        };
        JsValue::Number(val as f64)
    } else {
        invalid_view(vm)
    }
}

pub fn dataview_get_float32(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let (buf, base, size) = match get_dataview_info(&this) {
        Some(i) => i,
        None => return JsValue::Undefined,
    };
    let offset = args.first().map(|v| v.to_number()).unwrap_or(0.0);
    let off = offset as usize;
    let le = args.get(1).map(|v| v.to_boolean()).unwrap_or(false);
    let b = buf.borrow();
    if offset > -1.0 && off.checked_add(4).is_some_and(|end| end <= size) {
        let pos = base + off;
        let val = if le {
            f32::from_le_bytes([b[pos], b[pos + 1], b[pos + 2], b[pos + 3]])
        } else {
            f32::from_be_bytes([b[pos], b[pos + 1], b[pos + 2], b[pos + 3]])
        };
        JsValue::Number(val as f64)
    } else {
        invalid_view(vm)
    }
}

pub fn dataview_get_float64(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let (buf, base, size) = match get_dataview_info(&this) {
        Some(i) => i,
        None => return JsValue::Undefined,
    };
    let offset = args.first().map(|v| v.to_number()).unwrap_or(0.0);
    let off = offset as usize;
    let le = args.get(1).map(|v| v.to_boolean()).unwrap_or(false);
    let b = buf.borrow();
    if offset > -1.0 && off.checked_add(8).is_some_and(|end| end <= size) {
        let pos = base + off;
        let val = if le {
            f64::from_le_bytes([
                b[pos],
                b[pos + 1],
                b[pos + 2],
                b[pos + 3],
                b[pos + 4],
                b[pos + 5],
                b[pos + 6],
                b[pos + 7],
            ])
        } else {
            f64::from_be_bytes([
                b[pos],
                b[pos + 1],
                b[pos + 2],
                b[pos + 3],
                b[pos + 4],
                b[pos + 5],
                b[pos + 6],
                b[pos + 7],
            ])
        };
        JsValue::Number(val)
    } else {
        invalid_view(vm)
    }
}

// ── ArrayBuffer.prototype.slice ──

pub fn arraybuffer_slice(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let buf_rc = match get_buffer(&this) {
        Some(b) => b,
        None => return JsValue::Undefined,
    };
    let buf = buf_rc.borrow();
    let len = buf.len();
    let begin = args
        .first()
        .map(|v| {
            let n = v.to_number() as i64;
            if n < 0 {
                (len as i64 + n).max(0) as usize
            } else {
                (n as usize).min(len)
            }
        })
        .unwrap_or(0);
    let end = args
        .get(1)
        .map(|v| {
            let n = v.to_number() as i64;
            if n < 0 {
                (len as i64 + n).max(0) as usize
            } else {
                (n as usize).min(len)
            }
        })
        .unwrap_or(len);

    let new_len = if end > begin { end - begin } else { 0 };
    let new_buf = create_arraybuffer(vm, new_len);
    if let Some(new_rc) = get_buffer(&new_buf) {
        let mut dst = new_rc.borrow_mut();
        if new_len > 0 {
            dst[..new_len].copy_from_slice(&buf[begin..begin + new_len]);
        }
    }
    new_buf
}

/// Handle numeric index access on TypedArrays.
/// Called from the VM's `get_property_with_proto` for typed array objects.
pub fn typed_array_get_index(obj: &JsObject, index: usize) -> Option<JsValue> {
    if obj.internal_tag.as_deref() != Some(TYPED_ARRAY_TAG) {
        return None;
    }
    let byte_off = match obj.get(BYTE_OFF_KEY) {
        JsValue::Number(n) => n as usize,
        _ => return None,
    };
    let kind = match obj.get(KIND_KEY) {
        JsValue::Number(n) => TypedArrayKind::from_u8(n as u8),
        _ => return None,
    };
    let elem_size = kind.bytes_per_element();
    let buf_rc = obj.buffer_data.clone()?;
    let buf = buf_rc.borrow();
    let pos = byte_off.checked_add(index.checked_mul(elem_size)?)?;
    if index < obj.get(BYTE_LEN_KEY).to_number() as usize / elem_size
        && pos.checked_add(elem_size)? <= buf.len()
    {
        Some(JsValue::Number(read_element(&buf, pos, kind)))
    } else {
        None
    }
}

/// Handle numeric index write on TypedArrays.
pub fn typed_array_set_index(obj: &JsObject, index: usize, val: f64) -> bool {
    if obj.internal_tag.as_deref() != Some(TYPED_ARRAY_TAG) {
        return false;
    }
    let byte_off = match obj.get(BYTE_OFF_KEY) {
        JsValue::Number(n) => n as usize,
        _ => return false,
    };
    let kind = match obj.get(KIND_KEY) {
        JsValue::Number(n) => TypedArrayKind::from_u8(n as u8),
        _ => return false,
    };
    let elem_size = kind.bytes_per_element();
    let buf_rc = match obj.buffer_data.clone() {
        Some(b) => b,
        None => return false,
    };
    let mut buf = buf_rc.borrow_mut();
    if index < obj.get(BYTE_LEN_KEY).to_number() as usize / elem_size {
        if let Some(pos) = byte_off.checked_add(index * elem_size) {
            if pos
                .checked_add(elem_size)
                .is_some_and(|end| end <= buf.len())
            {
                write_element(&mut buf, pos, kind, val);
            }
        }
    }
    // Even out-of-range numeric keys must not become ordinary properties.
    true
}

#[cfg(test)]
mod tests {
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
