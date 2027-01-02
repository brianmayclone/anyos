// SPDX-License-Identifier: MIT
//! Which system folders only administrators may change. Runs the checks of
//! the kernel file on the host:
//! rustc --edition 2021 --test tests/security/protected_paths.rs
#![allow(dead_code, unused_imports)]
extern crate alloc;
mod syscall {
    pub mod windows {
        pub mod hives {
            pub fn fixed(_: &str) -> bool {
                false
            }
            pub fn hidden(_: &str) -> bool {
                false
            }
        }
    }
    pub mod handlers {
        pub mod authorization {
            pub const LINUX_RUNTIME: u32 = 1;
            pub const WINDOWS_RUNTIME: u32 = 2;
            pub const OWN_DRIVERS: u32 = 7;
            pub const APPLICATIONS: u32 = 9;
            pub fn applications(_: &str) -> bool {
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
    pub mod users {
        pub mod windows_setup {
            pub const UID: u16 = 900;
            pub fn available() -> bool {
                true
            }
            pub fn manages() -> bool {
                crate::task::scheduler::current_thread_uid() == UID && !SANDBOX.get()
            }
            std::thread_local!(pub static SANDBOX: std::cell::Cell<bool> = std::cell::Cell::new(false));
        }
    }
    pub mod scheduler {
        use super::capabilities;
        pub fn current_system_image() -> u32 {
            0
        }
        std::thread_local!(pub static CALLER: std::cell::Cell<u16> = std::cell::Cell::new(1000));
        pub fn current_thread_uid() -> u16 {
            CALLER.get()
        }
        pub fn current_thread_capabilities() -> u32 {
            capabilities::CAP_MANAGE_PERMS
        }
    }
}
#[path = "../../kernel/src/fs/vfs"]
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
    pub mod enter {
        std::thread_local!(pub static KERNEL: std::cell::Cell<bool> = std::cell::Cell::new(false));
        pub fn internal() -> bool {
            KERNEL.get()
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
    pub mod windows_shared {
        pub const DRIVE: &str = "/System/var/wxe/drive_c";
    }
    pub mod protected;
    #[test]
    fn only_the_kernel_writes_a_visit() {
        let file = "/System/var/assist/visit";
        for user in [0, 902, 1000] {
            crate::task::scheduler::CALLER.set(user);
            assert_eq!(protected::change(file), Err(FsError::PermissionDenied), "{user}");
        }
        enter::KERNEL.set(true);
        assert_eq!(protected::change(file), Ok(()));
        assert_eq!(protected::change("/System/init"), Err(FsError::PermissionDenied));
    }
    #[test]
    fn users_cannot_change_or_cover_system_folders() {
        for p in ["/System/init", "/System/Drivers", "/boot", "/x", "/Applications", "/Users", "/media/x", "/System/var/x"] {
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
    #[test]
    fn approved_installations_change_only_windows() {
        const DRIVE: &str = "/System/var/wxe/drive_c";
        let shared = ["Windows/System32/a.dll", "Program Files/Common Files/a", "Program Files (x86)/Common Files"];
        for p in shared {
            assert_eq!(protected::change(&format!("{DRIVE}/{p}")), Err(FsError::PermissionDenied), "{p}");
        }
        super::task::scheduler::CALLER.set(900);
        for p in shared {
            assert_eq!(protected::change(&format!("{DRIVE}/{p}")), Ok(()), "{p}");
        }
        for p in [
            "/System/init", "/System/Drivers/a.sys", "/System/Drivers/dev/a", "/System/etc/svc/a", "/System/users/passwd",
            "/boot/kernel.bin", "/x", "/Applications/A.app", "/System/var/lxe/rootfs/usr/bin/su", "/System/var/wxe",
            "/System/var/wxe/db/drive-map", "/System/var/wxe/drive_c", "/System/var/wxe/drive_c/Windows",
            "/System/var/wxe/drive_c/Program Files", "/System/var/wxe/drive_c/Windows/../../db/x",
        ] {
            assert_eq!(protected::change(p), Err(FsError::PermissionDenied), "{p}");
        }
        assert_eq!(protected::mount("/System/bin"), Err(FsError::PermissionDenied));
        // A link must not lead out, neither at the end of a path nor inside it.
        for from in ["Windows/System32", "Program Files/Common Files", "Program Files/A", "ProgramData/A"] {
            let from = format!("{DRIVE}/{from}/link");
            for to in ["/System/var/wxe/db", "/System/var/wxe", DRIVE, "/System/etc", "/System/bin", "/boot", "/Applications/A.app"] {
                for leaf in ["", "file", "folder/file"] {
                    // No account needs an approval for C:\name.
                    let open = to == DRIVE && !leaf.is_empty() && from.contains("/A/");
                    let expected = if open { Ok(()) } else { Err(FsError::PermissionDenied) };
                    assert_eq!(protected::alias(&from, to, leaf), expected, "{from} {to} {leaf}");
                    assert_eq!(protected::same_scope(&format!("{from}/{leaf}"), &format!("{to}/{leaf}")), open, "{from} {to} {leaf}");
                }
            }
        }
        // Services keep their profile, also in a sandbox, but not the folder itself.
        assert_eq!(protected::change(&format!("{DRIVE}/Users/Default/AppData/a")), Ok(()));
        assert_eq!(protected::change(&format!("{DRIVE}/Users/Default")), Err(FsError::PermissionDenied));
        for (to, leaf) in [("/System/var/wxe/db", "a"), (&format!("{DRIVE}/Windows/System32"), "a"), (DRIVE, "Users")] {
            assert_eq!(protected::alias(&format!("{DRIVE}/Users/Default/link"), to, leaf), Err(FsError::PermissionDenied), "{to}");
        }
        super::task::scheduler::CALLER.set(1000);
        // A folder of the user leads nowhere else, whatever its link says.
        for from in ["ProgramData/A/link", "Program Files/A/link", "Tools/link"] {
            for to in ["Windows", "Windows/System32", "Users/Default", "ProgramData/Microsoft/Windows/Start Menu/Programs/Startup"] {
                let to = format!("{DRIVE}/{to}");
                assert_eq!(protected::alias(&format!("{DRIVE}/{from}"), &to, "a"), Err(FsError::PermissionDenied), "{from} {to}");
            }
        }
        // Names with a dot or space at the end are other folders in exFAT.
        for p in ["Windows/Tasks/a.job", "Windows/Installer/a.msi", "Windows/System32/spool/drivers/a", "WINDOWS/./Fonts//a", "Tools/../Windows/a",
            "Users/Default/AppData/a", "Users/Default/../Default/a", "ProgramData/Microsoft/Windows/Start Menu/Programs/Startup/a.lnk"] {
            assert_eq!(protected::change(&format!("{DRIVE}/{p}")), Err(FsError::PermissionDenied), "{p}");
        }
        super::task::scheduler::CALLER.set(900);
        assert_eq!(protected::alias(&format!("{DRIVE}/Windows/System32/a"), &format!("{DRIVE}/Windows/SysWOW64"), "b"), Ok(()));
    }
}
