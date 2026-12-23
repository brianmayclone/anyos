// SPDX-License-Identifier: MIT
//! Which system folders only administrators may change. Runs the checks of
//! the kernel file on the host:
//! rustc --edition 2021 --test tests/security/protected_paths.rs
#![allow(dead_code, unused_imports)]
extern crate alloc;
mod syscall {
    pub mod handlers {
        pub mod authorization {
            pub const LINUX_RUNTIME: u32 = 1;
            pub const WINDOWS_RUNTIME: u32 = 2;
            pub const OWN_DRIVERS: u32 = 7;
            pub fn allowed(_: u32) -> bool {
                false
            }
            pub fn cache_worker(_: &[&str]) -> bool {
                false
            }
        }
    }
}
mod task {
    pub mod scheduler {
        pub fn current_system_image() -> u32 {
            0
        }
        pub fn current_thread_uid() -> u16 {
            1000
        }
    }
}
#[path = "."]
mod vfs {
    pub type FileDescriptor = u32;
    #[derive(Debug, PartialEq)]
    pub enum FsError {
        PermissionDenied,
        BadFd,
    }
    pub struct File {
        pub path: String,
    }
    impl File {
        pub fn name(&self) -> &str {
            &self.path
        }
    }
    pub mod confined {
        pub fn change(_: &str) -> Result<(), super::FsError> {
            Ok(())
        }
    }
    pub struct State {
        pub open_files: Vec<Option<File>>,
    }
    pub fn vfs_lock() -> Option<State> {
        None
    }
    pub mod tmpfs {
        pub enum Route {
            Native,
        }
        pub fn route(_: &str) -> Route {
            Route::Native
        }
    }
    pub mod path {
        pub fn normalize_path(path: &str) -> String {
            let mut parts = Vec::new();
            for part in path.split('/') {
                match part {
                    "" | "." => {}
                    ".." => drop(parts.pop()),
                    p => parts.push(p),
                }
            }
            format!("/{}", parts.join("/"))
        }
    }
    #[path = "../../kernel/src/fs/vfs/protected.rs"]
    pub mod protected;
    #[test]
    fn users_cannot_change_or_cover_system_folders() {
        for p in ["/System/init", "/System/Drivers", "/boot"] {
            assert_eq!(protected::change(p), Err(FsError::PermissionDenied));
            assert_eq!(protected::mount(p), Err(FsError::PermissionDenied));
        }
        assert_eq!(protected::change("/System/users/perm/1000/app"), Ok(()));
        assert_eq!(protected::mount("/System/var/lxe/rootfs/mnt"), Ok(()));
        assert_eq!(protected::mount("/Volumes/x"), Ok(()));
    }
}
