// SPDX-License-Identifier: MIT
//! Keep the source of a folder drop private to this message grid.

use alloc::{string::String, vec::Vec};

#[derive(Default)]
pub(super) struct MessageDrag {
    serial: u32,
    source: Option<Selection>,
}

#[derive(PartialEq)]
pub(super) struct Selection {
    pub account: String,
    pub folder: String,
    pub messages: Vec<(u32, String)>,
}

impl MessageDrag {
    fn token(&self) -> [u8; 8] {
        let mut bytes = [0; 8];
        bytes[..4].copy_from_slice(&anyos_std::process::getpid().to_le_bytes());
        bytes[4..].copy_from_slice(&self.serial.to_le_bytes());
        bytes
    }

    pub fn begin(&mut self, selection: Option<Selection>) -> Option<[u8; 8]> {
        self.source = selection.filter(|s| !s.messages.is_empty());
        self.source.as_ref()?;
        self.serial = self.serial.wrapping_add(1);
        Some(self.token())
    }

    pub fn cancel(&mut self) {
        self.source = None;
    }

    pub fn accept(&mut self, payload: &[u8], current: Option<Selection>) -> bool {
        let Some(source) = self.source.take() else { return false };
        payload == self.token() && current.as_ref() == Some(&source)
    }
}
