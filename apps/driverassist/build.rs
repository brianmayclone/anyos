fn main() {
    println!("cargo:rerun-if-env-changed=ASSIST_RELAY");
    // Only for tests of the window in a virtual machine, see tests/assist/radio.rs.
    println!("cargo:rerun-if-env-changed=ASSIST_TEST_RADIO");
    println!("cargo:rustc-check-cfg=cfg(assist_test_radio)");
    if std::env::var_os("ASSIST_TEST_RADIO").is_some() {
        println!("cargo:rustc-cfg=assist_test_radio");
    }
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "none" {
        return;
    }

    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let project_root = std::path::PathBuf::from(&manifest_dir)
        .parent()
        .unwrap() // apps/
        .parent()
        .unwrap() // project root
        .to_path_buf();
    let link_ld = project_root.join("libs").join("stdlib").join("link.ld");
    println!("cargo:rustc-link-arg=-T{}", link_ld.display());
    println!("cargo:rerun-if-changed={}", link_ld.display());
}
