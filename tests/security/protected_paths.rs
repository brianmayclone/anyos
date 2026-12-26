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
            pub const APPLICATIONS: u32 = 9;
            pub fn applications() -> bool {
                false
            }
            pub fn linux_tool() -> bool {
                false
            }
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
    pub mod capabilities {
        pub const CAP_MANAGE_PERMS: u32 = 1;
    }
    pub mod scheduler {
        use super::capabilities;
        pub fn current_system_image() -> u32 {
            0
        }
        pub fn current_thread_uid() -> u16 {
            1000
        }
        pub fn current_thread_capabilities() -> u32 {
            capabilities::CAP_MANAGE_PERMS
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
    pub mod fat_drive {
        pub fn change(_: &str) -> Result<(), super::FsError> {
            Ok(())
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
        for p in ["/System/init", "/System/Drivers", "/boot", "/x", "/Applications", "/Users", "/media/x"] {
            assert_eq!(protected::change(p), Err(FsError::PermissionDenied));
            assert_eq!(protected::mount(p), Err(FsError::PermissionDenied));
        }
        for p in ["/Applications/A.app", "/applications/a/B.app/Launch"] {
            assert_eq!(protected::change(p), Err(FsError::PermissionDenied));
        }
        for p in ["/System/users/perm/1000/app", "/tmp/a", "/Users/a/b", "/mnt/usb/a", "/Volumes/x/a"] {
            assert_eq!(protected::change(p), Ok(()));
        }
        assert_eq!(protected::mount("/System/var/lxe/rootfs/mnt"), Ok(()));
        assert_eq!(protected::mount("/Volumes/x"), Ok(()));
    }
}
