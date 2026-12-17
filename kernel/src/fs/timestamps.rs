//! File timestamp snapshots carried through directory lookup, stat and open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileTimes {
    pub atime: u32,
    pub mtime: u32,
    pub mtime_nsec: u32,
}

/// Backends with only last-modification time retain their old stat behaviour.
impl From<u32> for FileTimes {
    fn from(mtime: u32) -> Self {
        Self {
            atime: mtime,
            mtime,
            mtime_nsec: 0,
        }
    }
}

/// None leaves the corresponding on-disk field untouched.
#[derive(Clone, Copy)]
pub struct TimeUpdate {
    pub atime: Option<u32>,
    pub mtime: Option<(u32, u32)>,
}
