//! Exercise the real launcher with independent kernel permission decisions.
//! rustc --edition 2021 --test tests/compat/windows_launcher_environment.rs
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;

#[path = "../../libs/libwxecore/src/environment.rs"]
mod environment;

mod profile {
    pub fn folder() -> String {
        "Users/Test".into()
    }
}

mod process {
    pub fn getuid() -> u16 {
        1000
    }
}

mod registry_store {
    pub fn exists(_: &str, _: &str) -> bool {
        true
    }
    thread_local! {
        static CLASSES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    pub fn create(_: &str, key: &str) -> bool {
        // Only the current user's Classes key may be initialized here.
        assert_eq!(key, "80000001-000003E8/KSOFTWARE/KClasses");
        CLASSES.set(true);
        true
    }
    pub fn classes_created() -> bool {
        CLASSES.get()
    }
    pub fn write(_: &str, _: &str, _: &[u8]) -> bool {
        unreachable!()
    }
    pub fn values(_: &str, _: &str) -> Vec<String> {
        vec!["VName".into()]
    }
    pub fn read(_: &str, _: &str) -> Option<Vec<u8>> {
        Some(vec![1, 0, 0, 0, 65, 0, 0, 0])
    }
}

mod env {
    use std::cell::{Cell, RefCell};

    thread_local! {
        pub static INHERITED: Cell<Option<&'static str>> = const {Cell::new(None)};
        pub static MAY_WRITE: Cell<bool> = const {Cell::new(false)};
        pub static LIST: Cell<Option<&'static [u8]>> = const {Cell::new(None)};
        pub static WRITES: RefCell<Vec<(String,String)>> = const {RefCell::new(Vec::new())};
    }

    pub fn value(key: &str) -> Option<String> {
        assert_eq!(key, "WXE_COMPAT_BUILD");
        INHERITED.get().map(String::from)
    }

    pub fn set(key: &str, value: &str) -> u32 {
        WRITES.with_borrow_mut(|calls| calls.push((key.into(), value.into())));
        if MAY_WRITE.get() {
            0
        } else {
            u32::MAX
        }
    }

    pub fn list(buf: &mut [u8]) -> u32 {
        let Some(values) = LIST.get() else {
            return u32::MAX;
        };
        let copied = values.len().min(buf.len());
        buf[..copied].copy_from_slice(&values[..copied]);
        values.len() as u32
    }
}

#[test]
fn build_changes_depend_on_the_actual_set_result() {
    for inherited in [None, Some("17763"), Some("19041"), Some("19045")] {
        env::INHERITED.set(inherited);
        for allowed in [false, true] {
            env::MAY_WRITE.set(allowed);
            for wanted in ["19045", "17763", "19041"] {
                let change = inherited.unwrap_or("19045") != wanted;
                assert_eq!(environment::select_build(wanted), !change || allowed);
                let writes = env::WRITES.take();
                assert_eq!(writes.len(), usize::from(change));
                if change {
                    assert_eq!(writes[0], ("WXE_COMPAT_BUILD".into(), wanted.into()));
                }
            }
        }
    }
}

#[test]
fn preserve_inherited_variables_when_listing_is_denied() {
    env::MAY_WRITE.set(true);
    environment::publish("");
    assert!(env::WRITES.take().is_empty());
    env::LIST.set(Some(b"WXE_ENV_NAME=existing\0"));
    environment::publish("");
    assert!(env::WRITES.take().is_empty());
    env::LIST.set(Some(b""));
    environment::publish("");
    assert_eq!(
        env::WRITES.take(),
        vec![("WXE_ENV_Name".into(), "A".into())]
    );
}

#[test]
fn unknown_inherited_build_uses_kernel_default() {
    for invalid in ["", "other", "19045extra"] {
        env::INHERITED.set(Some(invalid));
        assert!(environment::select_build("19045"));
        assert!(env::WRITES.take().is_empty());
    }
}

#[test]
fn truncated_list_cannot_prove_a_variable_is_missing() {
    env::MAY_WRITE.set(true);
    env::LIST.set(Some(&[b'x'; 8193]));
    environment::publish("");
    assert!(env::WRITES.take().is_empty());
}

#[test]
fn initializes_current_user_classes_even_when_listing_is_denied() {
    env::LIST.set(None);
    environment::publish("");
    assert!(registry_store::classes_created());
    assert!(env::WRITES.take().is_empty());
}
