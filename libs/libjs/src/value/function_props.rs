//! Properties stored directly on a function.

use super::{JsStr, JsValue};
use crate::table::Table;
use alloc::string::String;
use core::ops::{Deref, DerefMut};

/// Marks the getter of a class static, stored next to the plain properties.
const GETTER: &str = "__get_";

/// A table that knows roughly which getters it ever held. Reads of a
/// function's members ask for one first, and hardly any function has any.
#[derive(Clone, Default)]
pub struct FunctionProps {
    table: Table<JsValue>,
    /// One bit for each hash of a name, modulo 64.
    getters: u64,
}

impl FunctionProps {
    pub fn insert(&mut self, key: String, value: JsValue) -> Option<JsValue> {
        self.insert_key(key.into(), value)
    }

    pub fn insert_key(&mut self, key: JsStr, value: JsValue) -> Option<JsValue> {
        if let Some(name) = key.strip_prefix(GETTER) {
            self.getters |= bit(name);
        }
        self.table.insert_key(key, value)
    }

    /// The getter of the static `name`.
    #[inline]
    pub(crate) fn getter(&self, name: &str) -> Option<&JsValue> {
        if self.getters == 0 || self.getters & bit(name) == 0 {
            return None;
        }
        self.table.get(&alloc::format!("{GETTER}{name}"))
    }
}

fn bit(name: &str) -> u64 {
    1 << (crate::table::hash(name) & 63)
}

/// For everything except adding names.
impl Deref for FunctionProps {
    type Target = Table<JsValue>;
    fn deref(&self) -> &Self::Target {
        &self.table
    }
}

impl DerefMut for FunctionProps {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.table
    }
}
