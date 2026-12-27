use libaxe::{arm64_shared_header, inspect, native_shared_header, x86_64_shared_header, Sample, RUNTIME};
use libzip::zip::ZipWriter;

fn elf(machine: u8) -> [u8; 64] {
    let mut data = [0; 64];
    data[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    data[16..24].copy_from_slice(&[3, 0, machine, 0, 1, 0, 0, 0]);
    data[52] = 64;
    data
}

#[test]
fn runtime_requires_native_elf64() {
    assert_eq!(
        RUNTIME,
        [
            "/System/axe/system/bin/linker64",
            "/System/axe/system/lib64/libc.so",
            "/System/axe/system/lib64/libart.so",
        ]
    );
    let arm = elf(183);
    assert!(arm64_shared_header(&arm));
    assert!(!x86_64_shared_header(&arm));
    assert!(!arm64_shared_header(&elf(62)));
    assert_eq!(native_shared_header(&arm), cfg!(target_arch = "aarch64"));
    assert_eq!(native_shared_header(&elf(62)), !cfg!(target_arch = "aarch64"));
    assert!(!arm64_shared_header(&arm[..63]));
    for (offset, value) in [(0, 0), (4, 1), (5, 2), (16, 2), (19, 1), (20, 0), (52, 48)] {
        let mut bad = arm;
        bad[offset] = value;
        assert!(!arm64_shared_header(&bad));
    }
}

// Use only the repository's XML fixture and its offline binary XML generator.
fn manifest(label: &str) -> Vec<u8> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/axe");
    let result = std::process::Command::new("python3")
        .current_dir(dir)
        .args([
            "-B",
            "-c",
            "import package,sys; sys.stdout.buffer.write(package.manifest(sys.argv[1]))",
            label,
        ])
        .output()
        .unwrap();
    assert!(result.status.success());
    result.stdout
}

#[test]
fn samples_choose_only_native_members() {
    let arm = ("arm64-v8a", 183);
    let intel = ("x86_64", 62);
    let (native, other) = if cfg!(target_arch = "aarch64") { (arm, intel) } else { (intel, arm) };
    for sample in [Sample::Orbit, Sample::Colors] {
        let xml = manifest(sample.name());
        let apk = |libs: &[(&str, u8)]| {
            let mut writer = ZipWriter::new();
            writer.add("AndroidManifest.xml", &xml, false);
            for &(abi, machine) in libs {
                let name = format!("lib/{abi}/lib{}.so", sample.name().to_ascii_lowercase());
                writer.add(&name, &elf(machine), false);
            }
            writer.finish()
        };
        for entries in [&[native][..], &[native, other], &[other, native]] {
            let mut bytes = apk(entries);
            let (off, size) = sample.range(bytes.clone()).unwrap();
            assert_eq!(&bytes[off as usize..(off + size) as usize], &elf(native.1));
            assert!(inspect(bytes.clone()).unwrap().contains(native.0));
            bytes[off as usize + 60] ^= 1;
            assert!(sample.range(bytes).is_none());
        }
        assert!(sample.range(apk(&[other])).is_none());
        assert!(sample.range(apk(&[(native.0, other.1)])).is_none());
        assert!(sample.range(apk(&[native, native])).is_none());
    }
}
