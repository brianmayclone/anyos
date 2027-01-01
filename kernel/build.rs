use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn build_aml() {
    println!("cargo:rerun-if-changed=../drivers/platform/acpi_power.h");
    println!("cargo:rerun-if-changed=../drivers/platform/acpi_thermal.h");
    println!("cargo:rerun-if-changed=../drivers/platform/acpi_speeds.h");
    println!("cargo:rerun-if-changed=../drivers/platform/acpi_events.h");
    println!("cargo:rerun-if-changed=../drivers/platform/acpi_intel_buttons.h");
    println!("cargo:rerun-if-changed=../drivers/platform/acpi_wmi_keys.h");
    println!("cargo:rerun-if-changed=../drivers/platform/acpi_vendor_keys.h");
    println!("cargo:rerun-if-changed=../drivers/platform/acpi_sleep.h");
    println!("cargo:rerun-if-changed=../drivers/platform/acpi_graphics.h");
    println!("cargo:rerun-if-changed=../drivers/network/iwl_wifi/board.h");
    println!("cargo:rerun-if-changed=../drivers/usb4/osc.h");
    println!("cargo:rerun-if-changed=../drivers/input/amd_i2c.h");
    let upstream = Path::new("../third_party/uacpi");
    let glue = Path::new("src/arch/x86/pad_aml");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut objects = Vec::new();
    println!(
        "cargo:rerun-if-changed={}",
        upstream.join("include").display()
    );
    for dir in [upstream.join("source"), glue.to_owned()] {
        println!("cargo:rerun-if-changed={}", dir.display());
        let mut sources: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|s| s == "c"))
            .collect();
        sources.sort();
        for source in sources {
            let object = out.join(source.file_name().unwrap()).with_extension("o");
            let mut compiler = Command::new("clang");
            // Table mappings are private snapshots. SystemMemory fields
            // require live NVS or device memory.
            if source.file_name().unwrap() == "default_handlers.c" {
                compiler.args([
                    "-Duacpi_kernel_map=anyos_aml_region_map",
                    "-Duacpi_system_memory_read=anyos_aml_memory_read",
                    "-Duacpi_system_memory_write=anyos_aml_memory_write",
                ]);
            }
            let status = compiler
                .args([
                    "--target=x86_64-unknown-none",
                    "-std=gnu11",
                    "-O2",
                    "-ffreestanding",
                    "-fno-stack-protector",
                    "-fno-pic",
                    "-mno-red-zone",
                    "-mgeneral-regs-only",
                    "-mcmodel=kernel",
                    "-DUACPI_USE_BUILTIN_STRING",
                    "-DUACPI_GPE_OBSERVER=anyos_event_source",
                    "-DUACPI_DEFAULT_LOOP_TIMEOUT_SECONDS=2",
                    "-DUACPI_DEFAULT_MAX_CALL_STACK_DEPTH=64",
                    "-I",
                ])
                .arg(upstream.join("include"))
                .arg("-c")
                .arg(&source)
                .arg("-o")
                .arg(&object)
                .status()
                .expect("clang for x86 ACPI");
            assert!(status.success(), "could not compile {}", source.display());
            objects.push(object);
        }
    }
    let archive = out.join("libanyos_acpi.a");
    if archive.exists() {
        fs::remove_file(&archive).unwrap();
    }
    assert!(Command::new("ar")
        .arg("crs")
        .arg(&archive)
        .args(objects)
        .status()
        .expect("archiver for x86 ACPI")
        .success());
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=anyos_acpi");
}

/// Vendor wireless drivers with a permissive license, unmodified in
/// `third_party`, plus their compatibility layer in `drivers/compat`.
fn build_wlan() {
    let compat = Path::new("../drivers/compat");
    let vendor = ["../third_party/rtw88", "../third_party/rtw89"].map(Path::new);
    for dir in [compat, vendor[0], vendor[1]] {
        println!("cargo:rerun-if-changed={}", dir.display());
    }
    let mut sources = Vec::new();
    for dir in [compat, &compat.join("linux"), vendor[0], vendor[1]] {
        sources.extend(
            fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().path())
                .filter(|p| p.extension().is_some_and(|s| s == "c")),
        );
    }
    sources.sort();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let object = |source: &Path| {
        let folder = source.parent().unwrap().file_name().unwrap().to_string_lossy();
        out.join(format!("wlan_{}_{}.o", folder, source.file_stem().unwrap().to_string_lossy()))
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(source) =
                    sources.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let mut compiler = Command::new("clang");
                    compiler.args([
                        "--target=x86_64-unknown-none",
                        "-std=gnu11",
                        "-O2",
                        "-ffreestanding",
                        "-fms-extensions",
                        "-fno-strict-aliasing",
                        "-fwrapv",
                        "-fno-stack-protector",
                        "-fno-pic",
                        "-mno-red-zone",
                        "-mgeneral-regs-only",
                        "-mcmodel=kernel",
                        "-ffunction-sections",
                        "-fdata-sections",
                        // A worker has a bounded stack.
                        "-Wframe-larger-than=8192",
                        "-Werror=frame-larger-than",
                    ]);
                    if vendor.iter().any(|v| source.starts_with(v)) || source.parent() == Some(compat) {
                        compiler.args(["-w", "-Werror=frame-larger-than"]);
                    }
                    let status = compiler
                        .arg("-I")
                        .arg(compat.join("include"))
                        .arg("-c")
                        .arg(source)
                        .arg("-o")
                        .arg(object(source))
                        .status()
                        .expect("clang for WLAN drivers");
                    assert!(status.success(), "could not compile {}", source.display());
                }
            });
        }
    });
    let archive = out.join("libanyos_wlan.a");
    let _ = fs::remove_file(&archive);
    assert!(Command::new("ar")
        .arg("crs")
        .arg(&archive)
        .args(sources.iter().map(|s| object(s)))
        .status()
        .expect("archiver for WLAN drivers")
        .success());
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=anyos_wlan");
}

/// Switches that no release may have: all but these, so that nobody has to add a new one.
fn test_switches() -> Vec<String> {
    const OTHERS: [&str; 8] = [
        "default", "debug-verbose", "driver-visit", "visit-drivers", "kept-drivers", "signed-drivers", "ps2-synaptics",
        "smbus-touchpad",
    ];
    let name = |(key, _): (String, String)| Some(key.strip_prefix("CARGO_FEATURE_")?.to_lowercase().replace('_', "-"));
    let mut all: Vec<_> = env::vars().filter_map(name).filter(|n| !OTHERS.contains(&n.as_str())).collect();
    all.sort();
    all
}

fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "none" {
        return;
    }

    println!("cargo:rerun-if-env-changed=ANYOS_VERSION");
    if let Ok(ver) = std::env::var("ANYOS_VERSION") {
        println!("cargo:rustc-env=ANYOS_VERSION={}", ver);
    }

    // The kernel says it at its start, and scripts/no_test_parts.sh looks for it.
    let switches = test_switches();
    if !switches.is_empty() {
        println!("cargo:rustc-env=ANYOS_TEST_SWITCHES=Kernel only for tests: {}", switches.join(", "));
    }

    println!("cargo:rerun-if-env-changed=ANYOS_ASM_OBJECTS");
    if let Ok(objects) = std::env::var("ANYOS_ASM_OBJECTS") {
        for obj in objects.split(',') {
            let obj = obj.trim();
            if !obj.is_empty() {
                println!("cargo:rustc-link-arg={}", obj);
                println!("cargo:rerun-if-changed={}", obj);
            }
        }
    }

    // Pass AP trampoline binary path as a cfg variable for include_bytes!
    println!("cargo:rerun-if-env-changed=ANYOS_AP_TRAMPOLINE");
    if let Ok(path) = std::env::var("ANYOS_AP_TRAMPOLINE") {
        println!("cargo:rustc-env=ANYOS_AP_TRAMPOLINE={}", path);
        println!("cargo:rerun-if-changed={}", path);
    }

    // Select linker script based on target architecture
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let target = std::env::var("TARGET").unwrap_or_default();

    if target.starts_with("aarch64") {
        println!("cargo:rustc-link-arg=-T{}/link_arm64.ld", manifest_dir);
        println!("cargo:rerun-if-changed=link_arm64.ld");
    } else {
        build_aml();
        build_wlan();
        println!("cargo:rustc-link-arg=-T{}/link.ld", manifest_dir);
        println!("cargo:rerun-if-changed=link.ld");
    }
}
