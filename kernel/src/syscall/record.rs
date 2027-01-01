//! Records with a fixed layout that programs read as plain bytes.
//!
//! Such a structure consists of its fields only: what alignment would leave
//! free is a field of its own. `record!` checks this while compiling, together
//! with the size that programs rely on.
//! Only the outer fields are compared: a field that is a structure itself needs
//! its own `record!`.

/// # Safety
/// The fields fill the structure without a gap. Implement it with `record!`.
pub(crate) unsafe trait Record: Sized {
    /// Offset and size of every field, in order.
    const FIELDS: &'static [(usize, usize)];
}

pub(crate) const fn field_size<R, F>(_: fn(&R) -> &F) -> usize {
    core::mem::size_of::<F>()
}

/// The number of leading bytes that belong to a field without interruption.
pub(crate) const fn filled(fields: &[(usize, usize)]) -> usize {
    let (mut end, mut i) = (0, 0);
    while i < fields.len() && fields[i].0 == end {
        end += fields[i].1;
        i += 1;
    }
    end
}

pub(crate) const fn check<R: Record>(size: usize) {
    assert!(core::mem::size_of::<R>() == size, "programs expect another size");
    assert!(filled(R::FIELDS) == size, "a gap in the record needs a field of its own");
}

/// `record!(Type, size; first, second, ...);` with all fields in order.
macro_rules! record {
    ($record:ty, $size:expr; $($field:ident),+ $(,)?) => {
        // SAFETY: `check` refuses a structure with a gap.
        unsafe impl $crate::syscall::record::Record for $record {
            const FIELDS: &'static [(usize, usize)] = &[$((
                core::mem::offset_of!($record, $field),
                $crate::syscall::record::field_size(|r: &$record| &r.$field),
            )),+];
        }
        const _: () = $crate::syscall::record::check::<$record>($size);
    };
}
pub(crate) use record;

pub(crate) fn bytes<R: Record>(records: &[R]) -> &[u8] {
    // SAFETY: every byte belongs to a field and has a value.
    unsafe { core::slice::from_raw_parts(records.as_ptr().cast(), core::mem::size_of_val(records)) }
}
