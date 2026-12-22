// SPDX-License-Identifier: MIT
//! Shared immutable text for string values and property names.
//!
//! Strings are passed around far more often than they are built. A clone only
//! counts a reference, and the hash used by property tables is kept with the
//! text. Appending to text without other owners happens in place.

use alloc::rc::Rc;
use alloc::string::String;
use core::cell::Cell;
use core::{borrow::Borrow, cmp::Ordering, fmt, ops::Deref};

struct Shared {
    text: String,
    /// Zero until the first use as a property name.
    hash: Cell<u32>,
}

#[derive(Clone)]
pub struct JsStr(Rc<Shared>);

impl JsStr {
    pub fn new(text: String) -> Self {
        Self(Rc::new(Shared { text, hash: Cell::new(0) }))
    }

    #[inline]
    pub(crate) fn key_hash(&self) -> u32 {
        match self.0.hash.get() {
            0 => {
                let hash = crate::table::hash(&self.0.text);
                self.0.hash.set(hash);
                hash
            }
            hash => hash,
        }
    }

    #[inline]
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    /// Text to change. It is copied first if there are other owners.
    pub fn make_mut(&mut self) -> &mut String {
        if Rc::get_mut(&mut self.0).is_none() {
            *self = Self::new(self.0.text.clone());
        }
        let shared = Rc::get_mut(&mut self.0).unwrap();
        shared.hash.set(0);
        &mut shared.text
    }
}

impl Deref for JsStr {
    type Target = String;

    #[inline]
    fn deref(&self) -> &String {
        &self.0.text
    }
}

impl Default for JsStr {
    fn default() -> Self {
        Self::new(String::new())
    }
}

impl From<String> for JsStr {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

impl From<&String> for JsStr {
    fn from(text: &String) -> Self {
        Self::new(text.clone())
    }
}

impl From<&str> for JsStr {
    fn from(text: &str) -> Self {
        Self::new(String::from(text))
    }
}

impl From<char> for JsStr {
    fn from(text: char) -> Self {
        Self::new(String::from(text))
    }
}

impl From<JsStr> for String {
    fn from(text: JsStr) -> Self {
        match Rc::try_unwrap(text.0) {
            Ok(shared) => shared.text,
            Err(text) => text.text.clone(),
        }
    }
}

impl PartialEq for JsStr {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.ptr_eq(other) || self.0.text == other.0.text
    }
}

impl Eq for JsStr {}

impl PartialEq<str> for JsStr {
    fn eq(&self, other: &str) -> bool {
        self.0.text == other
    }
}

impl PartialEq<&str> for JsStr {
    fn eq(&self, other: &&str) -> bool {
        self.0.text == *other
    }
}

impl PartialEq<String> for JsStr {
    fn eq(&self, other: &String) -> bool {
        self.0.text == *other
    }
}

impl PartialEq<JsStr> for str {
    fn eq(&self, other: &JsStr) -> bool {
        self == other.0.text
    }
}

impl PartialEq<JsStr> for &str {
    fn eq(&self, other: &JsStr) -> bool {
        *self == other.0.text
    }
}

impl PartialEq<JsStr> for String {
    fn eq(&self, other: &JsStr) -> bool {
        *self == other.0.text
    }
}

impl PartialOrd for JsStr {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for JsStr {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.text.cmp(&other.0.text)
    }
}

impl core::hash::Hash for JsStr {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.0.text.hash(state)
    }
}

impl Borrow<str> for JsStr {
    fn borrow(&self) -> &str {
        &self.0.text
    }
}

impl Borrow<String> for JsStr {
    fn borrow(&self) -> &String {
        &self.0.text
    }
}

impl AsRef<str> for JsStr {
    fn as_ref(&self) -> &str {
        &self.0.text
    }
}

impl fmt::Display for JsStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0.text, f)
    }
}

impl fmt::Debug for JsStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0.text, f)
    }
}
