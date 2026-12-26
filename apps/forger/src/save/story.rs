//! The campaign as a part of a saved world.

use anyos_std::json::Value;

use super::lore::{list, numbers};
use crate::story::Story;

pub(super) fn write(s: &Story) -> Value {
    list(s.pack().into_iter().map(|b| b as f64))
}

/// `None` for worlds without a story. One that cannot be read starts again.
pub(super) fn read(v: &Value) -> Option<Story> {
    v.as_array()?;
    let bytes: alloc::vec::Vec<u8> = numbers(v).into_iter().map(|n| n as u8).collect();
    Some(Story::unpack(&bytes).unwrap_or_default())
}
