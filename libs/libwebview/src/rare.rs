//! Values kept apart because few records need them.
//!
//! Boxes and styles exist once per word or node of a page. Their rare parts
//! are shared until written to, and absent with the usual values.
use alloc::sync::Arc;
use core::ops::{Deref, DerefMut};

/// The usual values of a part.
pub trait Usual: Sized + 'static {
    const USUAL: Self;
    fn usual() -> &'static Self;
}

/// A part that reads like its usual values until something is written to it.
/// Assign with `set_rare!` if the value may well be the usual one.
pub struct Rare<T: Usual>(pub(crate) Option<Arc<T>>);

impl<T: Usual> Clone for Rare<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Usual> Default for Rare<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Usual> Deref for Rare<T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        match &self.0 {
            Some(part) => part,
            None => T::usual(),
        }
    }
}

impl<T: Usual + PartialEq> Rare<T> {
    /// Drop a part that ended up with the usual values.
    pub fn settle(&mut self) {
        if self.0.as_ref().is_some_and(|part| **part == *T::usual()) {
            self.0 = None;
        }
    }
}

impl<T: Usual + Clone> DerefMut for Rare<T> {
    fn deref_mut(&mut self) -> &mut T {
        Arc::make_mut(self.0.get_or_insert_with(|| Arc::new(T::USUAL)))
    }
}

impl<T: Usual + PartialEq> PartialEq for Rare<T> {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) if Arc::ptr_eq(a, b) => true,
            _ => **self == **other,
        }
    }
}

/// Write to a rare part only if that changes something.
macro_rules! set_rare {
    ($bx:expr, $part:ident, $field:ident, $value:expr) => {{
        let value = $value;
        if $bx.$part.$field != value {
            $bx.$part.$field = value;
        }
    }};
}
pub(crate) use set_rare;

macro_rules! usual {
    ($type:ident { $($field:ident: $value:expr,)* }) => {
        impl Usual for $type {
            const USUAL: Self = Self { $($field: $value,)* };
            fn usual() -> &'static Self {
                static USUAL: $type = <$type as Usual>::USUAL;
                &USUAL
            }
        }
    };
}
pub(crate) use usual;
