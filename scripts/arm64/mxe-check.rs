//! Native anyOS launcher for the deterministic Mach-O cases in arm64.py.
#![no_std]
#![no_main]

use anyos_std::{format, println, process};

anyos_std::entry!(main);

fn main() {
    let env = ["MXE_ROOT=/System/mxe/root-arm64", "HOME=/tmp", "TMPDIR=/tmp", "LANG=C"];
    let mut passed = true;
    for (index, expected) in [42, 126, 42, 42, 126, 42].into_iter().enumerate() {
        let path = format!("/System/mxe/tests/case{}.macho", index);
        let args = [path.as_str(), "--check-mxtp"];
        let tid = process::mxe_spawn(&args[..if index == 5 { 2 } else { 1 }], &env);
        let result = if tid == 0 || tid == u32::MAX { u32::MAX } else { process::waitpid(tid) };
        let ok = result == expected;
        passed &= ok;
        println!("{} MXE case{} exit={} expected={}", if ok { "PASS" } else { "FAIL" }, index, result, expected);
    }
    if process::args(&mut [0; 256]).trim() == "--full" {
        for name in ["foundation-arm64", "appkit-arm64"] {
            let path = format!("/System/mxe/tests/{}", name);
            let tid = process::mxe_spawn(&[path.as_str()], &env);
            let result = if tid == 0 || tid == u32::MAX { u32::MAX } else { process::waitpid(tid) };
            passed &= result == 0;
            println!("{} MXE {} exit={} expected=0", if result == 0 { "PASS" } else { "FAIL" }, name, result);
        }
    }
    process::exit(if passed { 42 } else { 1 });
}
