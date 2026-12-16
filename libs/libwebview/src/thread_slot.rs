//! Browser work can run on separate UI, script and iframe snapshot threads.
//! Scope callback targets and layout scratch state to their owning thread.
//! The native anyOS getpid syscall returns the current thread ID.

#[cfg(feature = "host")]
macro_rules! thread_slot {
    (static $name:ident: $ty:ty) => {
        std::thread_local! {
            static $name: core::cell::RefCell<Option<$ty>> = const { core::cell::RefCell::new(None) };
        }
    };
}

#[cfg(not(feature = "host"))]
macro_rules! thread_slot {
    (static $name:ident: $ty:ty) => {
        static $name: crate::thread_slot::ThreadSlot<$ty> = crate::thread_slot::ThreadSlot::new();
    };
}

#[cfg(not(feature = "host"))]
pub(crate) struct ThreadSlot<T>(libstd::sync::Mutex<alloc::vec::Vec<(u32, T)>>);

#[cfg(not(feature = "host"))]
impl<T> ThreadSlot<T> {
    pub const fn new() -> Self {
        Self(libstd::sync::Mutex::new(alloc::vec::Vec::new()))
    }

    /// Keep critical sections short. Move values out before calling the
    /// renderer or JS, which can reenter the same code.
    pub fn replace(&self, value: Option<T>) -> Option<T> {
        let tid = anyos_std::process::getpid();
        let mut slots = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match (slots.iter().position(|(id, _)| *id == tid), value) {
            (Some(i), Some(next)) => Some(core::mem::replace(&mut slots[i].1, next)),
            (Some(i), None) => Some(slots.swap_remove(i).1),
            (None, Some(next)) => {
                slots.push((tid, next));
                None
            }
            (None, None) => None,
        }
    }

    pub fn with_borrow<R>(&self, f: impl FnOnce(&Option<T>) -> R) -> R
    where
        T: Clone,
    {
        let tid = anyos_std::process::getpid();
        let value = self
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(id, _)| *id == tid)
            .map(|(_, value)| value.clone());
        f(&value)
    }
}
