//! Names for the computer: python3 tests/host_rust.py tests/computer_name.rs
include!("../libs/libconf_schema/src/computer_name.rs");

#[test]
fn only_names_that_a_network_can_use() {
    for name in ["anyOS", "a", "7", "Office-PC-2", &"x".repeat(63)] {
        assert!(valid(name), "{name}");
    }
    for name in ["", "-", "-pc", "pc-", "my pc", "büro", "pc.home", "pc_1", "pc\n", "a\"b", &"x".repeat(64)] {
        assert!(!valid(name), "{name}");
    }
}
