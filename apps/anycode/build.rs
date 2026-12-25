/// Lists the files of the extension host, so that none can be forgotten.
fn extension_host(manifest_dir: &str) {
    let folder = std::path::Path::new(manifest_dir).join("extension-host");
    println!("cargo:rerun-if-changed={}", folder.display());
    let mut files: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|file| file.extension().is_some_and(|e| e == "js" || e == "py" || e == "sh" || e == "c" || e == "gradle" || e == "sed"))
        .collect();
    files.sort();
    let list: String = files
        .iter()
        .map(|file| format!("({:?}, include_str!({:?})),\n", file.file_name().unwrap().to_str().unwrap(), file))
        .collect();
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::write(out.join("extension_host.rs"), format!("&[\n{list}]")).unwrap();
}

fn main() {
    extension_host(&std::env::var("CARGO_MANIFEST_DIR").unwrap());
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
