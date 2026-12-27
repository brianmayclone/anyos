//! What became of an access to the memory of another process.

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Done,
    /// Nothing is mapped there right now.
    Absent,
    /// Device memory, or a page that other processes share.
    Denied,
    /// Another processor changes page tables. Release all locks and retry.
    Busy,
}
