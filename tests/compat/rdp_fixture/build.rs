fn main() {
    println!(
        "cargo:rustc-link-arg=-T{}/../../../libs/stdlib/link.ld",
        env!("CARGO_MANIFEST_DIR")
    );
}
