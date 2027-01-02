//! rustc --test --edition=2021 tests/file_versions.rs
//! Exercise the shared Finder and terminal operations against an in-memory
//! filesystem. No version store, volume or user files are accessed.
extern crate alloc;
extern crate self as anyos_std;

#[path = "../libs/libfiles/src/versions.rs"]
mod versions;

use std::cell::RefCell;
use std::{vec, vec::Vec};

#[allow(dead_code)]
#[path = "../libs/stdlib/src/error.rs"]
mod error;

const RESTORE_PART: &str = "/Users/test/.restore";
mod file_ops {
    use super::*;
    pub fn replace_by<E>(
        path: &str,
        write: impl Fn(&str) -> Result<(), E>,
        put: impl Fn(&str) -> Result<(), E>,
    ) -> Option<Result<(), E>> {
        assert_eq!(path, SOURCE);
        Some(write(RESTORE_PART).and_then(|_| put(RESTORE_PART)))
    }
}

const SOURCE: &str = "/Users/test/Älter.txt";
const TARGET: &str = "/Users/test/A copy.txt";
const ID: u64 = 0x8000_0001_0000_0002;

#[derive(Default, Debug, Copy, Clone, PartialEq, Eq)]
enum Failure {
    #[default]
    None,
    UnsafeHome,
    DirTaken,
    Gone,
    Read,
    Write,
    Flush,
    WrongOwner,
    SymbolicLink,
    Folder,
    CloseOutput,
    OtherVolume,
    Busy,
    Denied,
}

#[derive(Default)]
struct Store {
    fail: Failure,
    many: bool,
    declared: u64,
    data: Vec<u8>,
    cursor: usize,
    dir: Option<String>,
    private: bool,
    part: Option<Vec<u8>>,
    target: Option<Vec<u8>>,
    input_open: bool,
    output_open: bool,
    flushed: bool,
    calls: Vec<&'static str>,
}

thread_local!(static STORE: RefCell<Store> = RefCell::default());

fn with<T>(f: impl FnOnce(&mut Store) -> T) -> T {
    STORE.with(|s| f(&mut s.borrow_mut()))
}

mod user_dirs {
    pub fn home() -> Option<String> {
        Some("/Users/test".into())
    }
}
mod process {
    pub fn getuid() -> u16 {
        1000
    }
}
mod sys {
    pub fn random_strong(bytes: &mut [u8]) -> bool {
        bytes.fill(12);
        true
    }
}

#[path = "../libs/stdlib/src/fs"]
mod fs {
    use super::*;
    use error::Error;
    pub const PATH_MAX: usize = 1023;
    const SYS_FILE_VERSIONS: u32 = 752;
    #[allow(dead_code)]
    #[path = "versions.rs"]
    pub mod versions;

    fn prepare_path(path: &str, buf: &mut [u8]) {
        buf[..path.len()].copy_from_slice(path.as_bytes());
        buf[path.len()] = 0;
    }

    fn syscall4(num: u32, op: u64, a: u64, b: u64, c: u64) -> u32 {
        assert_eq!(num, SYS_FILE_VERSIONS);
        // The binding supplies a terminated path and either a byte buffer,
        // a reference to a u64, or a second path, all live during this call.
        let path = |ptr: u64| unsafe { std::ffi::CStr::from_ptr(ptr as *const _).to_bytes() };
        assert_eq!(path(a), SOURCE.as_bytes());
        with(|s| match op {
            1 => {
                s.calls.push("list");
                if s.many {
                    let count = 65u32;
                    let capacity = c as usize / 32;
                    let written = capacity.min(count as usize);
                    let out = unsafe { std::slice::from_raw_parts_mut(b as *mut u8, written * 32) };
                    for (i, row) in out.chunks_exact_mut(32).enumerate() {
                        row[..8].copy_from_slice(&(ID + (count as usize - i) as u64).to_le_bytes());
                    }
                    return count;
                }
                assert!(c >= 64);
                let out = unsafe { std::slice::from_raw_parts_mut(b as *mut u8, 64) };
                let words = [ID + 1, 37, 300, 400, ID, s.declared, 100, 200];
                for (field, value) in out.chunks_exact_mut(8).zip(words) {
                    field.copy_from_slice(&value.to_le_bytes());
                }
                2
            }
            2 | 4 => {
                assert_ne!(b, 0, "a null DELETE would remove every version");
                assert_eq!(unsafe { *(b as *const u64) }, ID);
                if op == 4 {
                    s.calls.push("delete");
                    return 0;
                }
                s.calls.push("open");
                if s.fail == Failure::Gone {
                    return u32::MAX;
                }
                s.input_open = true;
                3
            }
            3 => {
                assert_eq!(path(b), RESTORE_PART.as_bytes());
                assert!(s.flushed && !s.input_open && !s.output_open);
                assert_eq!(s.part.take().unwrap(), s.data);
                s.calls.push("restore");
                match s.fail {
                    Failure::Busy => (-16i32) as u32,
                    Failure::Denied => (-13i32) as u32,
                    _ => 0,
                }
            }
            _ => panic!("unexpected operation {op}"),
        })
    }

    pub fn full_size(_: &str, short: u32) -> u64 {
        short as u64
    }

    pub fn lstat(path: &str, stat: &mut [u32; 7]) -> u32 {
        with(|s| {
            let uid = match path {
                "/Users" => 0,
                "/Users/test" if s.fail == Failure::UnsafeHome => 1001,
                "/Users/test" => 1000,
                _ if Some(path) == s.dir.as_deref() => 1000,
                _ if s.part.is_some() => {
                    let part = s.part.as_ref().unwrap();
                    assert_eq!(path, format!("{}/copy", s.dir.as_ref().unwrap()));
                    *stat = [0, part.len() as u32, 0, 1000, 0, 0, 0];
                    match s.fail {
                        Failure::Folder => stat[0] = 1,
                        Failure::SymbolicLink => stat[2] = 1,
                        Failure::WrongOwner => stat[3] = 1001,
                        _ => (),
                    }
                    return 0;
                }
                _ => return u32::MAX,
            };
            *stat = [1, 0, 0, uid, 0, if s.private { 0xf00 } else { 0 }, 0];
            0
        })
    }
    pub fn mkdir(path: &str) -> u32 {
        assert!(path.starts_with("/Users/test/."));
        with(|s| {
            if s.fail == Failure::DirTaken {
                return u32::MAX;
            }
            s.dir = Some(path.to_owned());
            0
        })
    }
    pub fn chmod(path: &str, mode: u16) -> u32 {
        with(|s| {
            assert_eq!(Some(path), s.dir.as_deref());
            s.private = mode == 0xf00;
            0
        })
    }
    pub struct Entry {
        pub name: String,
    }
    pub fn read_dir(_: &str) -> Result<std::iter::Empty<Entry>, ()> {
        Ok(std::iter::empty())
    }

    pub struct File {
        fd: u32,
    }
    impl File {
        pub fn create(path: &str) -> error::Result<Self> {
            with(|s| {
                if path != RESTORE_PART {
                    assert!(s.private);
                    assert_eq!(path, format!("{}/copy", s.dir.as_ref().unwrap()));
                }
                s.output_open = true;
                s.part = Some(Vec::new());
                Ok(File { fd: 4 })
            })
        }
        pub fn read(&mut self, buffer: &mut [u8]) -> error::Result<usize> {
            with(|s| {
                assert!(s.input_open && self.fd == 3);
                if s.fail == Failure::Read && s.cursor > 0 {
                    return Err(Error::from_errno(5));
                }
                let n = 3.min(buffer.len()).min(s.data.len() - s.cursor);
                buffer[..n].copy_from_slice(&s.data[s.cursor..s.cursor + n]);
                s.cursor += n;
                Ok(n)
            })
        }
        pub fn write_all(&mut self, data: &[u8]) -> error::Result<()> {
            with(|s| {
                assert!(s.output_open && self.fd == 4);
                let part = s.part.as_mut().unwrap();
                if s.fail == Failure::Write && !part.is_empty() {
                    return Err(Error::from_errno(28));
                }
                part.extend_from_slice(data);
                Ok(())
            })
        }
        pub fn fd(&self) -> u32 {
            self.fd
        }
        pub fn finish(self) -> error::Result<()> {
            with(|s| {
                if s.fail == Failure::CloseOutput {
                    Err(Error::from_errno(5))
                } else {
                    Ok(())
                }
            })
        }
    }
    impl Drop for File {
        fn drop(&mut self) {
            with(|s| match self.fd {
                3 => s.input_open = false,
                4 => s.output_open = false,
                fd => panic!("unexpected fd {fd}"),
            });
        }
    }
    pub fn fsync(fd: i32) -> bool {
        with(|s| {
            assert!(s.output_open && fd == 4);
            s.flushed = s.fail != Failure::Flush;
            s.flushed
        })
    }
    pub fn rename_new(old: &str, new: &str) -> Result<(), i32> {
        with(|s| {
            assert!(!s.input_open && !s.output_open && s.flushed);
            assert_eq!(old, format!("{}/copy", s.dir.as_ref().unwrap()));
            assert_eq!(new, TARGET);
            s.calls.push("publish");
            if s.target.is_some() {
                return Err(17);
            }
            if s.fail == Failure::OtherVolume {
                return Err(18);
            }
            s.target = s.part.take();
            Ok(())
        })
    }
    pub fn unlink(path: &str) -> u32 {
        with(|s| {
            let dir = s.dir.as_ref().unwrap();
            if path == dir {
                assert!(s.part.is_none());
                s.dir = None;
            } else {
                assert_eq!(path, format!("{dir}/copy"));
                assert!(!s.output_open);
                s.part = None;
            }
            0
        })
    }
}

#[test]
fn no_zero_id_or_truncated_path_reaches_the_kernel() {
    assert!(versions::delete(SOURCE, 0).is_err());
    assert!(versions::restore(SOURCE, 0).is_err());
    assert!(versions::open(SOURCE, 0).is_err());
    assert!(versions::save(SOURCE, 0, TARGET).is_err());
    for name in ["", "a\0b", &"x".repeat(fs::PATH_MAX + 1)] {
        assert!(versions::list(name).is_err());
        assert!(versions::save(SOURCE, ID, name).is_err());
    }
    with(|s| assert!(s.calls.is_empty()));
}

#[test]
fn destructive_actions_use_the_full_selected_id() {
    with(|s| s.data = b"restored content".to_vec());
    versions::restore(SOURCE, ID).unwrap();
    versions::delete(SOURCE, ID).unwrap();
    with(|s| assert_eq!(s.calls, ["open", "restore", "delete"]));
}

fn copy(data: &[u8], declared: u64, fail: Failure, taken: bool) -> Result<(), &'static str> {
    let existing = taken.then(|| b"original".to_vec());
    with(|s| {
        *s = Store {
            fail,
            data: data.to_vec(),
            declared,
            target: existing.clone(),
            ..Store::default()
        }
    });
    let result = versions::save(SOURCE, ID, TARGET);
    with(|s| {
        assert!(!s.input_open && !s.output_open);
        assert!(s.part.is_none() && s.dir.is_none());
        if result.is_ok() {
            assert_eq!(s.target.as_deref(), Some(data));
            assert_eq!(s.calls, ["list", "open", "publish"]);
        } else {
            assert_eq!(s.target, existing);
            if !taken && fail != Failure::OtherVolume {
                assert!(!s.calls.contains(&"publish"), "{fail:?}");
            }
        }
    });
    result
}

#[test]
fn short_reads_and_empty_files_are_complete() {
    for data in [b"".as_slice(), b"abcdef\0gh"] {
        copy(data, data.len() as u64, Failure::None, false).unwrap();
    }
}

#[test]
fn size_must_match_the_selected_record_exactly() {
    for size in [0, 5, 7, 0x1_0000_0006] {
        assert!(copy(b"abcdef", size, Failure::None, false).is_err());
    }
}

#[test]
fn existing_target_and_unsupported_rename_never_fall_back_to_truncation() {
    assert!(copy(b"abcdef", 6, Failure::None, true).is_err());
    assert!(copy(b"abcdef", 6, Failure::OtherVolume, false).is_err());
}

#[test]
fn failed_copies_leave_no_partial_file_or_open_descriptor() {
    use Failure::*;
    for fail in [
        UnsafeHome,
        DirTaken,
        Gone,
        Read,
        Write,
        Flush,
        WrongOwner,
        SymbolicLink,
        Folder,
        CloseOutput,
    ] {
        assert!(copy(b"abcdef", 6, fail, false).is_err(), "{fail:?}");
    }
}

#[test]
fn list_decodes_all_four_words_and_preserves_order() {
    with(|s| s.declared = 1 << 36);
    let list = versions::list(SOURCE).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, ID + 1);
    let old = list[1];
    assert_eq!(
        (old.id, old.size, old.modified, old.saved),
        (ID, 1 << 36, 100, 200)
    );
}

#[test]
fn list_retries_when_the_history_outgrows_the_initial_buffer() {
    with(|s| s.many = true);
    let list = versions::list(SOURCE).unwrap();
    assert_eq!(list.len(), 65);
    assert_eq!(list.first().unwrap().id, ID + 65);
    assert_eq!(list.last().unwrap().id, ID + 1);
    with(|s| assert_eq!(s.calls, ["list", "list"]));
}

#[test]
fn failed_restore_copy_never_requests_replacement() {
    for fail in [
        Failure::Gone,
        Failure::Read,
        Failure::Flush,
        Failure::CloseOutput,
    ] {
        with(|s| {
            *s = Store {
                fail,
                data: b"old".to_vec(),
                ..Store::default()
            }
        });
        assert!(versions::restore(SOURCE, ID).is_err());
        with(|s| {
            assert_eq!(s.calls, ["open"]);
            assert!(!s.input_open && !s.output_open);
        });
    }
}

#[test]
fn only_busy_restore_asks_to_close_the_file() {
    for (fail, expected) in [
        (Failure::Busy, (3, versions::RESTORE_BUSY)),
        (Failure::Denied, (1, "Could not restore the file version.")),
    ] {
        with(|s| {
            *s = Store {
                fail,
                data: b"old".to_vec(),
                ..Store::default()
            }
        });
        let error = versions::restore(SOURCE, ID).unwrap_err();
        assert_eq!(error.report(), expected);
        with(|s| assert_eq!(s.calls, ["open", "restore"]));
    }
}
