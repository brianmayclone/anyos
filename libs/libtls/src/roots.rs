//! The authorities that anyOS trusts: Mozilla's list, the one of Firefox. It
//! is a file of the system that `sysupdate roots` keeps current. Every program
//! also carries the list of its build and uses the newer one.
//!
//! Format: `MAGIC`, date as year, month and day in one u32, number as u16,
//! then for each authority its name, its public key and its name constraints,
//! each with a u16 length in front. All numbers are little-endian.

use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicPtr, Ordering};
use pki_types::{Der, TrustAnchor};

pub const MAGIC: &[u8] = b"anyOS roots 1\n";
pub const PATH: &str = "/System/etc/ssl/roots.bin";
pub const MAX_SIZE: usize = 512 * 1024;
static BUILT_IN: &[u8] = include_bytes!("../../../sysroot/System/etc/ssl/roots.bin");

pub struct Roots {
    /// Year, month and day in one number, such as 20261225.
    pub date: u32,
    pub(crate) anchors: Vec<TrustAnchor<'static>>,
}

impl Roots {
    /// None if anything about the file is wrong.
    pub fn parse(data: &[u8]) -> Option<Self> {
        let mut rest = data.strip_prefix(MAGIC)?;
        let mut take = |n: usize| {
            let (part, tail) = rest.split_at_checked(n)?;
            rest = tail;
            Some(part)
        };
        let date = u32::from_le_bytes(take(4)?.try_into().ok()?);
        let count = u16::from_le_bytes(take(2)?.try_into().ok()?);
        let mut part = || {
            let length = u16::from_le_bytes(take(2)?.try_into().ok()?);
            Some(Der::from(take(length.into())?.to_vec()))
        };
        let mut anchors = Vec::with_capacity(count.into());
        for _ in 0..count {
            let (subject, subject_public_key_info, limits) = (part()?, part()?, part()?);
            let name_constraints = (!limits.is_empty()).then_some(limits);
            anchors.push(TrustAnchor { subject, subject_public_key_info, name_constraints });
        }
        // An empty or tiny list would lock everybody out.
        (rest.is_empty() && anchors.len() >= 20 && date > 20200101).then_some(Self { date, anchors })
    }

    pub fn len(&self) -> usize {
        self.anchors.len()
    }

    pub fn is_empty(&self) -> bool {
        self.anchors.is_empty()
    }

    /// The names of the authorities in alphabetical order.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = self.anchors.iter().map(|a| crate::trust::common_name(&a.subject)).collect();
        names.sort();
        names
    }
}

/// The list in use. A program reads it once.
pub fn roots() -> &'static Roots {
    static LIST: AtomicPtr<Roots> = AtomicPtr::new(core::ptr::null_mut());
    let mut list = LIST.load(Ordering::Acquire);
    if list.is_null() {
        let own = Roots::parse(BUILT_IN).expect("built-in authorities");
        let system = crate::system::read(PATH, MAX_SIZE).and_then(|data| Roots::parse(&data));
        let best = system.filter(|system| system.date >= own.date).unwrap_or(own);
        let new = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(best));
        list = match LIST.compare_exchange(core::ptr::null_mut(), new, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => new,
            Err(other) => {
                // SAFETY: nobody else saw this list.
                drop(unsafe { alloc::boxed::Box::from_raw(new) });
                other
            }
        };
    }
    // SAFETY: a published list is never changed or freed.
    unsafe { &*list }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_lists_are_refused() {
        let list = Roots::parse(BUILT_IN).unwrap();
        assert!(list.len() > 100);
        assert!(list.names().iter().any(|name| name == "ISRG Root X1"));
        assert!(Roots::parse(&BUILT_IN[..BUILT_IN.len() - 1]).is_none());
        assert!(Roots::parse(&[BUILT_IN, &[0]].concat()).is_none());
        assert!(Roots::parse(&BUILT_IN[1..]).is_none());
        assert!(Roots::parse(&[MAGIC, &20261225u32.to_le_bytes(), &[0, 0]].concat()).is_none());
        for cut in 0..200 {
            assert!(Roots::parse(&BUILT_IN[..cut]).is_none());
        }
    }
}
