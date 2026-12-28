// The generator reads what the build of libwxecore for x86-64 left behind.
fn main() {
    println!("cargo:rerun-if-env-changed=WXE_AMD64_PARTS");
    let parts = std::env::var("WXE_AMD64_PARTS").expect("scripts/arm64/build-wxe-amd64.py starts this");
    let out = std::env::var("OUT_DIR").unwrap();
    for name in ["profile32.res", "msvcrt.bin", "dll_routes.txt", "ui_routes.txt"] {
        let from = format!("{parts}/{name}");
        println!("cargo:rerun-if-changed={from}");
        std::fs::copy(&from, format!("{out}/{name}")).unwrap_or_else(|error| panic!("{from}: {error}"));
    }
}
