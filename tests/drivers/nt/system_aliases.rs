// SPDX-License-Identifier: MIT
//! Host coverage of NT device aliases in the shared driver domain.
use super::{context, expect, interfaces, register, OK};

const COLLISION: u32 = 0xc000_0035;
const MISSING: u32 = 0xc000_0034;
const INVALID_PATH: u32 = 0xc000_0039;
const LINK: &str = r"\DosDevices\Panel";
const ALIAS: &str = r"\??\pANEL";
const TARGET: &str = r"\Device\Grün📺";

fn counted(text: &[u16]) -> [u64; 2] {
    let len = (text.len() * 2) as u64;
    [len | (len << 16), text.as_ptr() as u64]
}

fn create(link: &str, target: &str) -> u32 {
    let link: Vec<_> = link.encode_utf16().collect();
    let target: Vec<_> = target.encode_utf16().collect();
    unsafe { interfaces::create_link(counted(&link).as_ptr().cast(), counted(&target).as_ptr().cast()) }
}

fn delete(link: &str) -> u32 {
    let link: Vec<_> = link.encode_utf16().collect();
    unsafe { interfaces::delete_link(counted(&link).as_ptr().cast()) }
}

fn resolve(link: &str) -> Result<String, u32> {
    let link: Vec<_> = link.encode_utf16().collect();
    unsafe { interfaces::resolve_link(counted(&link).as_ptr().cast()) }
}

#[test]
fn aliases_are_not_registry_or_pnp_interfaces() {
    let guid = [9; 16];
    let real = register(47, &guid, "", OK);
    let text: Vec<_> = LINK.encode_utf16().collect();
    let alias = counted(&text);
    assert_eq!(create(LINK, TARGET), OK);
    unsafe {
        assert_eq!(interfaces::interface_id(alias.as_ptr().cast()), Err(MISSING));
        assert_eq!(interfaces::enable(alias.as_ptr().cast(), 1), MISSING);
        expect(&guid, 0, 0, &[]);
        expect(&guid, 0, 1, &[&real]);
        expect(&[0; 16], 0, 1, &[]);
        assert_eq!(interfaces::enable(real.ptr(), 1), OK);
        expect(&guid, 0, 0, &[&real]);
        assert!(interfaces::interface_id(real.ptr()).is_ok());
    }
    assert_eq!(resolve(LINK).unwrap(), TARGET);
}

#[test]
fn dos_aliases_share_a_name_and_preserve_the_counted_target() {
    assert_eq!(resolve(ALIAS).unwrap(), ALIAS);
    assert_eq!(create(LINK, TARGET), 0);
    assert_eq!(create(ALIAS, r"\Device\Other"), COLLISION);
    for name in [LINK, ALIAS, r"\dOsDeViCeS\PANEL"] {
        assert_eq!(resolve(name).unwrap(), TARGET);
    }
    assert_eq!(delete(ALIAS), 0);
    assert_eq!(delete(LINK), MISSING);
    assert_eq!(resolve(LINK).unwrap(), LINK);
}

#[test]
fn links_follow_chains_and_stop_on_cycles() {
    let next = r"\??\Next";
    assert_eq!(create(ALIAS, next), 0);
    assert_eq!(create(next, TARGET), 0);
    assert_eq!(resolve(LINK).unwrap(), TARGET);
    assert_eq!(delete(next), 0);
    assert_eq!(resolve(LINK).unwrap(), next);
    assert_eq!(create(next, LINK), 0);
    assert_eq!(resolve(ALIAS), Err(INVALID_PATH));
    assert_eq!(delete(ALIAS), 0);
    assert_eq!(resolve(next).unwrap(), LINK);
}

#[test]
fn teardown_clears_only_the_specified_domain() {
    let first = context::domain().unwrap();
    assert_eq!(create(LINK, TARGET), 0);
    context::CURRENT.set(Some(Default::default()));
    assert_eq!(resolve(LINK).unwrap(), LINK);
    assert_eq!(delete(ALIAS), MISSING);
    let other = r"\Device\Second";
    assert_eq!(create(ALIAS, other), 0);
    first.stop();
    assert!(first.interfaces.lock().is_empty());
    assert_eq!(resolve(LINK).unwrap(), other);
    context::CURRENT.set(Some(first));
    assert_ne!(create(LINK, TARGET), OK);
}

#[test]
fn malformed_counted_names_cannot_create_or_remove_links() {
    let text: Vec<_> = LINK.encode_utf16().collect();
    let valid = counted(&text);
    let unpaired = [0xd800u16];
    let bad = [
        [valid[0] - 1, valid[1]], // odd byte count
        [valid[0] - (2 << 16), valid[1]], // length exceeds capacity
        [valid[0], 0],
        counted(&unpaired),
    ];
    let name = valid.as_ptr().cast();
    unsafe {
        assert_ne!(interfaces::create_link(core::ptr::null(), name), 0);
        assert_ne!(interfaces::create_link(name, core::ptr::null()), 0);
        assert_ne!(interfaces::delete_link(core::ptr::null()), 0);
        for raw in &bad {
            let malformed = raw.as_ptr().cast();
            assert_ne!(interfaces::create_link(malformed, name), 0);
            assert_ne!(interfaces::create_link(name, malformed), 0);
        }
        assert_eq!(create(LINK, TARGET), 0);
        for raw in &bad {
            assert_ne!(interfaces::delete_link(raw.as_ptr().cast()), 0);
            assert_eq!(resolve(ALIAS).unwrap(), TARGET);
        }
    }
}

#[test]
fn aliases_cannot_shadow_the_display_kernel_or_bus_objects() {
    for name in [r"\Device\DxgKrnl", r"\device\ntpnp_pci0000", r"\Device\NTPNP_PCIfF01"] {
        assert_eq!(create(name, TARGET), COLLISION);
        assert_eq!(resolve(name).unwrap(), name);
    }
    assert_eq!(create(ALIAS, r"\Device\DxgKrnl"), OK);
    assert_eq!(resolve(ALIAS).unwrap(), r"\Device\DxgKrnl");
}
