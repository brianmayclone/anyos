// SPDX-License-Identifier: MIT
//! ACPI 6.6 §11.3, PNP0C0B. Passive enumeration only. Do not execute AML,
//! change cooling policy or write to the embedded controller.
use super::{list, lookup, number, Value};

pub(super) fn id(value: &[u8]) -> bool {
    matches!(value, b"\x0dPNP0C0B\0" | b"\x0c\x41\xd0\x0c\x0b")
}

#[derive(Clone, Copy)]
pub(super) struct Fan {
    status: Value,
    speed: Value,
}

impl Fan {
    pub(super) fn discover(body: &[u8], ec: &[u8]) -> Self {
        let status = match lookup(body, b"_STA") {
            Some(None) => Value::Number(0xf),
            Some(Some(v)) => number(body, ec, v),
            None => Value::Missing,
        };
        let speed = match list(body, ec, b"_FST", 3) {
            Some([Value::Number(0), _, speed]) => speed,
            _ => Value::Missing,
        };
        Self { status, speed }
    }

    pub(super) fn sample(self, read: &mut impl FnMut(u8) -> Option<u8>) -> Option<u32> {
        if self.status.read(read)? & 1 == 0 {
            return None;
        }
        Some(self.speed.read(read).unwrap_or(u32::MAX))
    }
}
