// SPDX-License-Identifier: MIT
//! Exercise major upgrades through the real request pipe and on-disk cache.
use super::{fs, worker_pipe};
use std::io::Cursor;
use std::path::Path;

const OLD: &str = "{3BDB6920-8A74-46C9-BDE8-AB876113ADB1}";
const NEW: &str = "{3BDB6920-8A74-46C9-BDE8-AB876113ADB2}";
const EXTRA: &[u8] = b"second version only";
const CLASS: &str = r"Software\Classes\CLSID\{4E08583D-7783-43A7-87C4-DF9B68715533}";

fn package(root: &Path, newer: bool, remove: bool) -> Vec<u8> {
    build_package(root, newer, remove, Variant::Files)
}

enum Variant {
    Files,
    Registry(&'static str),
    Conditional(&'static str),
}

fn build_package(root: &Path, newer: bool, remove: bool, variant: Variant) -> Vec<u8> {
    let run = |program: &str, args: &[&str]| {
        let out = std::process::Command::new(program)
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{program}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    };
    let version = if newer { "2.0.0" } else { "1.0.0" };
    let mut source = include_str!("windows_msi_payload.wxs").replace("1.0.0", version);
    if newer {
        source = source
            .replace(&OLD[1..37], &NEW[1..37])
            .replace("second.txt", "extra.txt");
    }
    if let Variant::Registry(key) = variant {
        let marker = if newer { 22 } else { 11 };
        source = source.replace(
            "</Component>",
            &format!(
                r#"<RegistryValue Root="HKCU" Key="{key}" Name="Release" Type="integer" Value="{marker}"/>
                   <RegistryValue Root="HKCU" Key="{key}" Name="Build" Type="integer" Value="{marker}"/>
                   </Component>"#
            ),
        );
    }
    if matches!(variant, Variant::Conditional(_)) {
        source = source
            .replace(
                r#"<File Id="Second""#,
                r#"</Component>
              <Component Id="Conditional" Guid="4E08583D-7783-43A7-87C4-DF9B68715534">
                <File Id="Second" KeyPath="yes""#,
            )
            .replace(
                "</Feature>",
                r#"<ComponentRef Id="Conditional"/></Feature>"#,
            );
    }
    for (name, data) in [
        ("probe.wxs", source.as_bytes()),
        ("hello.txt", version.as_bytes()),
        ("second.txt", b"first version only"),
        ("extra.txt", EXTRA),
    ] {
        std::fs::write(root.join(name), data).unwrap();
    }
    run("wixl", &["-o", "probe.msi", "probe.wxs"]);
    if let Variant::Conditional(expr) = variant {
        let table = run("msiinfo", &["export", "probe.msi", "Component"]);
        let text = String::from_utf8(table).unwrap();
        assert!(text.contains("\t\tSecond"));
        std::fs::write(
            root.join("Component.idt"),
            text.replace("\t\tSecond", &format!("\t{expr}\tSecond")),
        )
        .unwrap();
        run("msibuild", &["probe.msi", "-i", "Component.idt"]);
    }
    let mut actions = run(
        "msiinfo",
        &["export", "probe.msi", "InstallExecuteSequence"],
    );
    actions.extend_from_slice(b"FindRelatedProducts\t\t25\r\n");
    if remove {
        actions.extend_from_slice(b"RemoveExistingProducts\t\t1450\r\n");
    }
    let code = "{0D75C738-9CA0-4FBC-B79D-43FD1DAC4747}";
    let table = format!(
        "UpgradeCode\tVersionMin\tVersionMax\tLanguage\tAttributes\tRemove\tActionProperty\r\n\
         s38\tS20\tS20\tS255\ti4\tS255\ts72\r\n\
         Upgrade\tUpgradeCode\tVersionMin\tVersionMax\tLanguage\tAttributes\r\n\
         {code}\t\t{version}\t\t1\t\tOLDPRODUCT\r\n\
         {code}\t{version}\t\t\t258\t\tNEWER\r\n"
    );
    std::fs::write(root.join("InstallExecuteSequence.idt"), actions).unwrap();
    std::fs::write(root.join("Upgrade.idt"), table).unwrap();
    run(
        "msibuild",
        &[
            "probe.msi",
            "-i",
            "InstallExecuteSequence.idt",
            "-i",
            "Upgrade.idt",
        ],
    );
    std::fs::read(root.join("probe.msi")).unwrap()
}

fn install(data: &[u8]) -> Vec<u32> {
    worker_pipe(1, data.len() as u32, Cursor::new(data.to_vec()), "")
}

fn product(code: &'static str, op: u16) -> Vec<u32> {
    worker_pipe(op, code.len() as u32, Cursor::new(code.as_bytes()), "")
}

#[test]
#[ignore = "requires wixl, msiinfo and msibuild on PATH"]
fn upgrade_restores_previous_product_after_short_write() {
    let root = std::env::temp_dir().join(format!("wxe-upgrade-{}", std::process::id()));
    let drive = root.join("drive");
    let base = drive.join("Program Files (x86)");
    let dir = base.join("MsiDemo");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir_all(&base).unwrap();
    std::fs::create_dir_all(drive.join("Windows/Temp")).unwrap();
    let previous = fs::DRIVE.replace(drive.to_str().unwrap().into());
    let old = package(&root, false, true);
    let no_remove = package(&root, true, false);
    let new = package(&root, true, true);
    let old_cache = dir.join("wxe-3bdb6920-8a74-46c9-bde8-ab876113adb1.msi");
    let new_cache = dir.join("wxe-3bdb6920-8a74-46c9-bde8-ab876113adb2.msi");
    let receipt = dir.join(".wxe-msi");
    assert_eq!(install(&old), [0]);
    let proof = std::fs::read(&receipt).unwrap();
    let check_old = || {
        assert_eq!(product(OLD, 3)[0], 0);
        assert_eq!(product(NEW, 3), [1605]);
        assert_eq!(std::fs::read(&receipt).unwrap(), proof);
        assert_eq!(std::fs::read(&old_cache).unwrap(), old);
        assert_eq!(std::fs::read(dir.join("hello.txt")).unwrap(), b"1.0.0");
        assert_eq!(
            std::fs::read(dir.join("second.txt")).unwrap(),
            b"first version only"
        );
        assert!(!dir.join("extra.txt").exists() && !new_cache.exists());
    };
    assert_ne!(install(&no_remove), [0]);
    check_old();
    // A component selected only during upgrade would disappear from the
    // removal plan once the old product is gone.
    let control = build_package(&root, true, true, Variant::Conditional("1"));
    assert_eq!(install(&control), [0]);
    assert_eq!(std::fs::read(dir.join("extra.txt")).unwrap(), EXTRA);
    assert_eq!(product(NEW, 2), [0]);
    assert!(!dir.exists());
    assert_eq!(install(&old), [0]);
    let conditional = build_package(&root, true, true, Variant::Conditional("OLDPRODUCT"));
    assert_eq!(install(&conditional), [1638]);
    check_old();
    // Never start removing an old package from an invalid receipt.
    let mut broken = proof.clone();
    broken[0] ^= 1;
    std::fs::write(&receipt, &broken).unwrap();
    assert_ne!(install(&new), [0]);
    assert_eq!(std::fs::read(&receipt).unwrap(), broken);
    std::fs::write(&receipt, &proof).unwrap();
    check_old();
    fs::FAIL_PAYLOAD.set(Some(EXTRA));
    let failure = install(&new);
    assert_eq!(
        fs::FAIL_PAYLOAD.take(),
        None,
        "never wrote the new file: {failure:?}"
    );
    assert_eq!(failure, [1603]);
    check_old();
    // Uninstall by code exercises the restored cache and its ownership data.
    assert_eq!(product(OLD, 2), [0]);
    assert!(!dir.exists());
    assert_eq!(install(&old), [0]);
    assert_eq!(install(&new), [0]);
    assert_ne!(install(&old), [0]);
    assert_eq!(product(NEW, 3)[0], 0);
    assert_eq!(product(OLD, 3), [1605]);
    assert_eq!(std::fs::read(&new_cache).unwrap(), new);
    assert_eq!(std::fs::read(dir.join("hello.txt")).unwrap(), b"2.0.0");
    assert_eq!(std::fs::read(dir.join("extra.txt")).unwrap(), EXTRA);
    assert!(!dir.join("second.txt").exists() && !old_cache.exists());
    assert_eq!(product(NEW, 2), [0]);
    assert!(!dir.exists());
    fs::DRIVE.set(previous);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires wixl, msiinfo and msibuild on PATH"]
fn upgrade_restores_registry_and_files_after_second_write_is_denied() {
    registry_upgrade(r"Software\UpgradeTest", false);
}

#[test]
#[ignore = "requires wixl, msiinfo and msibuild on PATH"]
fn upgrade_restores_legacy_user_classes_in_native_view() {
    registry_upgrade(CLASS, true);
}

#[test]
#[ignore = "requires wixl, msiinfo and msibuild on PATH"]
fn upgrade_restores_redirected_user_classes_in_original_view() {
    registry_upgrade(CLASS, false);
}

fn registry_upgrade(key: &'static str, legacy: bool) {
    use super::windows_msi_media::{exchange, FAIL_SET, REGISTRY};

    let classes = key == CLASS;
    let root = std::env::temp_dir().join(format!(
        "wxe-upgrade-reg-{classes}-{legacy}-{}",
        std::process::id()
    ));
    let drive = root.join("drive");
    let base = drive.join("Program Files (x86)");
    let dir = base.join("MsiDemo");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir_all(&base).unwrap();
    std::fs::create_dir_all(drive.join("Windows/Temp")).unwrap();
    let previous = fs::DRIVE.replace(drive.to_str().unwrap().into());
    let old = build_package(&root, false, true, Variant::Registry(key));
    let new = build_package(&root, true, true, Variant::Registry(key));
    let receipt = dir.join(".wxe-msi");
    let check_registry = |view: u32, marker: u32| {
        let expected = [4u32, 4, marker].map(u32::to_le_bytes).concat();
        REGISTRY.with(|registry| {
            let values = registry.borrow();
            assert_eq!(values.len(), 2);
            for name in ["Release", "Build"] {
                assert_eq!(values[&format!("{view} {key}{name}")], expected);
            }
        });
    };
    assert_eq!(exchange(1, old.clone(), ""), 0);
    check_registry(1, 11);
    let marked = b";;!ClassViews=2";
    let fresh = std::fs::read(&receipt).unwrap();
    assert_eq!(&fresh[32..], if classes { &marked[..] } else { &[][..] });
    if legacy {
        // The original single-feature receipt held just the package digest.
        // Before view separation the stored HKCU values were in the native view.
        std::fs::write(&receipt, super::msi::sha256::sha256(&old)).unwrap();
        REGISTRY.with(|registry| {
            let mut values = registry.borrow_mut();
            for name in ["Release", "Build"] {
                let bytes = values.remove(&format!("1 {key}{name}")).unwrap();
                assert!(values.insert(format!("17 {key}{name}"), bytes).is_none());
            }
        });
    }
    let old_view = if legacy { 17 } else { 1 };
    let proof = std::fs::read(&receipt).unwrap();
    check_registry(old_view, 11);
    // The old product has been removed. Fail after one new value is live.
    // The client rejects a duplicate insertion or a removal of the wrong bytes.
    FAIL_SET.set(2);
    assert_eq!(exchange(1, new.clone(), ""), 1603);
    assert_eq!(FAIL_SET.take(), 0);
    check_registry(old_view, 11);
    assert_eq!(std::fs::read(&receipt).unwrap(), proof);
    assert_eq!(
        std::fs::read(dir.join("wxe-3bdb6920-8a74-46c9-bde8-ab876113adb1.msi")).unwrap(),
        old
    );
    assert_eq!(product(OLD, 3)[0], 0);
    assert_eq!(product(NEW, 3), [1605]);
    assert_eq!(std::fs::read(dir.join("hello.txt")).unwrap(), b"1.0.0");
    assert!(!dir.join("extra.txt").exists());
    assert_eq!(exchange(1, new, ""), 0);
    check_registry(1, 22);
    assert_eq!(&std::fs::read(&receipt).unwrap()[32..], &fresh[32..]);
    assert_eq!(product(OLD, 3), [1605]);
    assert_eq!(product(NEW, 3)[0], 0);
    assert_eq!(std::fs::read(dir.join("extra.txt")).unwrap(), EXTRA);
    assert_eq!(exchange(2, NEW.as_bytes().to_vec(), ""), 0);
    assert!(REGISTRY.with(|registry| registry.borrow().is_empty()));
    assert!(!dir.exists());
    fs::DRIVE.set(previous);
    std::fs::remove_dir_all(root).unwrap();
}
