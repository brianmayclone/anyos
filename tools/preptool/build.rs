fn main() {
    println!("cargo:rerun-if-changed=../../apps/installer/Icon.ico");
    // Icon, name and manifest of the Windows program
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") && cfg!(windows) {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("../../apps/installer/Icon.ico");
        r.set("ProductName", "anyOS Install-Preparation").set("FileDescription", "anyOS Install-Preparation");
        r.set_manifest_file("windows.manifest");
        r.compile().unwrap();
    }
}
