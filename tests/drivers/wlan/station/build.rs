fn main() {
    // Objects of the compatibility layer, the driver and the VFIO host.
    let objects = std::env::var("WLAN_OBJECTS").expect("set WLAN_OBJECTS to the object directory");
    println!("cargo:rerun-if-env-changed=WLAN_OBJECTS");
    println!("cargo:rerun-if-changed={objects}");
    for entry in std::fs::read_dir(&objects).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "o") {
            println!("cargo:rustc-link-arg={}", path.display());
        }
    }
    println!("cargo:rustc-link-arg=-no-pie");
}
