#![no_std]
#![no_main]
anyos_std::entry!(main);
#[path = "../../../system/compositor/shared/src/dock_icon.rs"]
mod dock_icon;
mod play;
use anyos_std::{println, process};

fn run(path: &str, args: &str) -> ! {
    let tid = process::axe_spawn(path, args);
    if tid == 0 || tid == u32::MAX {
        println!("axe: cannot start {}", path);
        process::exit(1)
    }
    process::exit(process::waitpid(tid));
}

// Exercise two independently linked Bionic processes. Bound the total wait
// so a failed endpoint never leaves a test server running in the background.
fn binder_test() -> ! {
    let mut tids = [0u32; 2];
    let mut failed = false;
    for (i, name) in ["/system/bin/binder-server", "/system/bin/binder-client"]
        .iter()
        .enumerate()
    {
        let tid = process::axe_spawn("/System/axe/system/bin/linker64", name);
        if tid == 0 || tid == u32::MAX {
            failed = true;
            break;
        }
        tids[i] = tid;
    }
    for _ in 0..500 {
        if failed {
            break;
        }
        for tid in &mut tids {
            if *tid == 0 {
                continue;
            }
            let status = process::try_waitpid(*tid);
            if status != process::STILL_RUNNING {
                *tid = 0;
                failed |= status != 0;
            }
        }
        if tids == [0, 0] {
            process::exit(u32::from(failed));
        }
        process::sleep(20);
    }
    for tid in tids {
        if tid != 0 {
            process::kill(tid);
        }
    }
    println!("axe: Binder test failed or timed out");
    process::exit(1)
}

fn main() {
    let mut buf = [0; 512];
    let raw = process::args(&mut buf);
    let args = anyos_std::args::parse(raw, b"");
    match &args.positional[..args.pos_count] {
        ["inspect", path] => match libaxe::inspect_file(path) {
            Ok(report) => println!(
                "{}\nSignature unverified. No APK installation or launch.",
                report
            ),
            Err(e) => {
                println!("axe: {}", e);
                process::exit(1)
            }
        },
        ["play"] => play::start(libaxe::Sample::Orbit),
        ["sample"] => play::start(libaxe::Sample::Colors),
        ["doctor"] => {
            println!("AXE experimental. Runtime ELF headers only.");
            let mut ok = true;
            for path in libaxe::RUNTIME {
                let result = libaxe::probe(path);
                ok &= result == Some(true);
                println!(
                    "{}  {}",
                    path,
                    match result {
                        Some(true) => "ELF64 x86_64",
                        Some(false) => "unexpected header",
                        None => "missing or unreadable",
                    }
                );
            }
            if !ok {
                process::exit(1)
            }
        }
        ["aegis"] => {
            println!("AXE Aegis compatibility test (synthetic account only)");
            run("/System/axe/system/bin/linker64", "/system/bin/aegis-probe")
        }
        ["java"] => run("/System/axe/system/bin/linker64", "/system/bin/art-probe"),
        ["art"] => run(
            "/System/axe/system/bin/linker64",
            "/system/bin/dalvikvm64 -help",
        ),
        ["dex"] => run(
            "/System/axe/system/bin/linker64",
            "/system/bin/dexdump -c /system/framework/core-libart.jar",
        ),
        ["binder"] => binder_test(),
        ["linker"] => run("/System/axe/system/bin/linker64", "--help"),
        ["bionic"] => run(
            "/System/axe/system/bin/linker64",
            "/system/bin/bionic-probe",
        ),
        ["run", name] => {
            let Some(path) = libaxe::executable(name) else {
                println!("axe: invalid system executable name");
                process::exit(2)
            };
            run(&path, "")
        }
        _ => {
            println!(
                "Usage: axe doctor | inspect FILE.apk | linker | bionic | binder | dex | art | java | aegis | run NAME | play | sample"
            );
            process::exit(2)
        }
    }
}
