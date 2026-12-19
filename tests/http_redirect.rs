//! Run with rustc +stable --edition 2021 --test tests/http_redirect.rs
extern crate alloc;
#[allow(dead_code)]
#[path = "../libs/libhttp/src/url.rs"]
mod url;
#[path = "../libs/libhttp/src/redirect.rs"]
mod redirect;
