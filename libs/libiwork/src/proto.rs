// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Fields of Protobuf messages. A field that is asked for as something else than it
//! is counts as missing.

use alloc::{string::String, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value<'a> {
    Number(u64),
    Wide(u64),
    Short(u32),
    Bytes(&'a [u8]),
}

/// Takes a number from the front.
pub fn varint(bytes: &mut &[u8]) -> Option<u64> {
    let mut number = 0;
    for shift in (0..64).step_by(7) {
        let (byte, rest) = bytes.split_first()?;
        *bytes = rest;
        number |= u64::from(byte & 127) << shift;
        if byte & 128 == 0 {
            return Some(number);
        }
    }
    None
}

fn field<'a>(bytes: &mut &'a [u8]) -> Option<(u32, Value<'a>)> {
    let key = varint(bytes)?;
    let mut take = |size: usize| {
        let (part, rest) = bytes.split_at_checked(size)?;
        *bytes = rest;
        Some(part)
    };
    let value = match key & 7 {
        0 => Value::Number(varint(bytes)?),
        1 => Value::Wide(u64::from_le_bytes(take(8)?.try_into().ok()?)),
        5 => Value::Short(u32::from_le_bytes(take(4)?.try_into().ok()?)),
        2 => {
            let size = usize::try_from(varint(bytes)?).ok()?;
            let (part, rest) = bytes.split_at_checked(size)?;
            *bytes = rest;
            Value::Bytes(part)
        }
        _ => return None,
    };
    Some((u32::try_from(key >> 3).ok().filter(|id| *id > 0)?, value))
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Message<'a>(pub &'a [u8]);

impl<'a> Message<'a> {
    /// All fields, up to the first one that is broken
    pub fn fields(self) -> impl Iterator<Item = (u32, Value<'a>)> {
        let mut rest = self.0;
        core::iter::from_fn(move || field(&mut rest))
    }

    /// Can all fields be read?
    pub fn is_sound(self) -> bool {
        let mut rest = self.0;
        while !rest.is_empty() {
            if field(&mut rest).is_none() {
                return false;
            }
        }
        true
    }

    fn all(self, id: u32) -> impl Iterator<Item = Value<'a>> {
        self.fields().filter(move |(field, _)| *field == id).map(|(_, value)| value)
    }

    /// Of several values the last one counts.
    pub fn value(self, id: u32) -> Option<Value<'a>> {
        self.all(id).last()
    }

    pub fn number(self, id: u32) -> Option<u64> {
        if let Value::Number(number) = self.value(id)? { Some(number) } else { None }
    }

    /// A number that may be negative
    pub fn signed(self, id: u32) -> Option<i64> {
        self.number(id).map(|number| number as i64)
    }

    pub fn flag(self, id: u32) -> Option<bool> {
        self.number(id).map(|number| number != 0)
    }

    /// A finite number with a fraction
    pub fn float(self, id: u32) -> Option<f64> {
        let number = match self.value(id)? {
            Value::Short(bits) => f64::from(f32::from_bits(bits)),
            Value::Wide(bits) => f64::from_bits(bits),
            _ => return None,
        };
        number.is_finite().then_some(number)
    }

    /// Four bytes as they are
    pub fn short(self, id: u32) -> Option<u32> {
        if let Value::Short(bits) = self.value(id)? { Some(bits) } else { None }
    }

    pub fn bytes(self, id: u32) -> Option<&'a [u8]> {
        if let Value::Bytes(bytes) = self.value(id)? { Some(bytes) } else { None }
    }

    pub fn text(self, id: u32) -> Option<String> {
        self.bytes(id).map(|bytes| String::from_utf8_lossy(bytes).into_owned())
    }

    pub fn message(self, id: u32) -> Option<Message<'a>> {
        self.bytes(id).map(Message)
    }

    pub fn messages(self, id: u32) -> impl Iterator<Item = Message<'a>> {
        self.all(id).filter_map(|value| if let Value::Bytes(bytes) = value { Some(Message(bytes)) } else { None })
    }

    /// The number of the object that a field refers to
    pub fn reference(self, id: u32) -> Option<u64> {
        self.message(id)?.number(1)
    }

    pub fn references(self, id: u32) -> impl Iterator<Item = u64> + 'a {
        self.messages(id).filter_map(|to| to.number(1))
    }

    /// Numbers one by one or packed into one field
    pub fn numbers(self, id: u32) -> Vec<u64> {
        let mut found = Vec::new();
        for value in self.all(id) {
            match value {
                Value::Number(number) => found.push(number),
                Value::Bytes(mut bytes) => found.extend(core::iter::from_fn(|| varint(&mut bytes))),
                _ => {}
            }
        }
        found
    }

    pub fn floats(self, id: u32) -> Vec<f64> {
        let short = |bits: u32| f64::from(f32::from_bits(bits));
        let mut found = Vec::new();
        for value in self.all(id) {
            match value {
                Value::Short(bits) => found.push(short(bits)),
                Value::Bytes(bytes) => {
                    found.extend(bytes.chunks_exact(4).map(|b| short(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))));
                }
                _ => {}
            }
        }
        found.iter_mut().filter(|number| !number.is_finite()).for_each(|number| *number = 0.0);
        found
    }
}
