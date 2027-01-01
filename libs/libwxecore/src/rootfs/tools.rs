// SPDX-License-Identifier: MIT
//! Each width uses a single program which dispatches on its image name.
macro_rules! tools {
    ($($name:literal),+) => {
        &[$(
            (concat!("Windows/System32/", $name, ".exe"), include_bytes!(concat!(env!("OUT_DIR"), "/tools64.exe")) as &[u8]),
            (concat!("Windows/SysWOW64/", $name, ".exe"), include_bytes!(concat!(env!("OUT_DIR"), "/tools32.exe")) as &[u8]),
        )+]
    };
}

pub(super) static FILES: &[(&str, &[u8])] = tools!(
    "choice", "where", "findstr", "xcopy", "robocopy",
    "tasklist", "taskkill", "reg", "sc", "icacls"
);
