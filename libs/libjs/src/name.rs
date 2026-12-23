// SPDX-License-Identifier: MIT
//! Text of a name in source code.
//!
//! Scripts hold millions of names, nearly all of them a few characters long.
//! Those are stored in place, so that reading, copying and dropping syntax
//! trees does not allocate.

use alloc::boxed::Box;
use alloc::string::String;
use core::{borrow::Borrow, cmp::Ordering, fmt, hash, ops::Deref};

const INLINE: usize = 14;

#[derive(Clone)]
enum Text {
    Inline(u8, [u8; INLINE]),
    /// Boxed twice to keep names small. Few are this long.
    Heap(Box<Box<str>>),
}

#[derive(Clone)]
pub struct Name(Text);

const _: () = assert!(core::mem::size_of::<Name>() == 16);

impl Name {
    #[inline]
    pub const fn new() -> Self {
        Name(Text::Inline(0, [0; INLINE]))
    }

    #[inline]
    fn inline(text: &str) -> Option<Self> {
        let mut bytes = [0; INLINE];
        bytes.get_mut(..text.len())?.copy_from_slice(text.as_bytes());
        Some(Name(Text::Inline(text.len() as u8, bytes)))
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        match &self.0 {
            // SAFETY: Only `inline` fills the bytes, from a whole `str`.
            Text::Inline(len, bytes) => unsafe { core::str::from_utf8_unchecked(bytes.get_unchecked(..*len as usize)) },
            Text::Heap(text) => text,
        }
    }
}

impl Default for Name {
    fn default() -> Self {
        Self::new()
    }
}

impl Deref for Name {
    type Target = str;
    #[inline]
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl From<&str> for Name {
    #[inline]
    fn from(text: &str) -> Self {
        Self::inline(text).unwrap_or_else(|| Name(Text::Heap(Box::new(text.into()))))
    }
}

impl From<&Name> for Name {
    fn from(name: &Name) -> Self {
        name.clone()
    }
}

impl From<String> for Name {
    fn from(text: String) -> Self {
        Self::inline(&text).unwrap_or_else(|| Name(Text::Heap(Box::new(text.into_boxed_str()))))
    }
}

impl From<Name> for String {
    fn from(name: Name) -> Self {
        match name.0 {
            Text::Heap(text) => text.into_string(),
            Text::Inline(..) => name.as_str().into(),
        }
    }
}

impl From<Name> for crate::text::JsStr {
    fn from(name: Name) -> Self {
        String::from(name).into()
    }
}

impl Borrow<str> for Name {
    fn borrow(&self) -> &str {
        self
    }
}

impl AsRef<str> for Name {
    fn as_ref(&self) -> &str {
        self
    }
}

impl PartialEq for Name {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for Name {}

impl PartialEq<str> for Name {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for Name {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialOrd for Name {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Name {
    fn cmp(&self, other: &Self) -> Ordering {
        self.as_str().cmp(other.as_str())
    }
}

impl hash::Hash for Name {
    fn hash<H: hash::Hasher>(&self, state: &mut H) {
        self.as_str().hash(state)
    }
}

impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(f)
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.as_str(), f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_and_long_names_keep_their_text() {
        for text in ["", "e", "größe", "exactly_14_byt", "one_more_than_1", "ein deutlich längerer Name als alle anderen"] {
            let name = Name::from(text);
            assert_eq!(name, text);
            assert_eq!(name.clone(), Name::from(String::from(text)));
            assert_eq!(String::from(name), text);
        }
    }
}
