//! rustc +stable --edition 2021 --test tests/compat/store.rs -o /tmp/store-test
extern crate alloc;
#[path = "../../apps/store/src/catalog.rs"]
mod catalog;
