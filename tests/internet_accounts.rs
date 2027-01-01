//! rustc +stable --edition 2021 --test tests/internet_accounts.rs
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
extern crate self as libhttp_client;
pub mod hashmap {
    pub use std::collections::HashMap;
}
#[path = "../libs/stdlib/src/i18n/languages.rs"]
mod languages;
pub mod i18n {
    pub use crate::languages::polish_month;
    pub fn either(_: &'static str, german: &'static str) -> &'static str {
        german
    }
    pub fn lang() -> &'static str {
        "de"
    }
    pub fn day_of_month(day: u32) -> String {
        day.to_string()
    }
}
/// The part of the system that reads and stores the time zone
pub mod fs {
    pub fn read_to_string(_: &str) -> Result<String, u32> {
        Err(2)
    }
    pub fn write_bytes(_: &str, _: &[u8]) -> Result<(), u32> {
        Err(2)
    }
}
pub mod sys {
    pub fn uptime_ms() -> u32 {
        0
    }
    pub fn time(_: &mut [u8; 8]) -> u32 {
        0
    }
}
#[path = "../libs/stdlib/src/timezone.rs"]
pub mod timezone;
#[path = "../apps/calendar/src/date.rs"]
mod date;
#[path = "../apps/calendar/src/graph.rs"]
mod graph;
#[path = "../libs/stdlib/src/json.rs"]
pub mod json;
#[path = "../apps/calendar/src/model.rs"]
mod model;
#[path = "../apps/accounts/src/store.rs"]
mod store;
use date::Tz;
use store::{Entry, Store};
const ID: &str = "0123456789abcdef0123456789abcdef";
#[test]
fn permissions_and_removal() {
    for mask in 1..=7 {
        let mut s = Store {
            revision: 5,
            entries: vec![Entry {
                id: ID.into(),
                email: "example@example.invalid".into(),
                enabled: mask,
                refresh: "test-only".into(),
            }],
        };
        assert_eq!(Store::parse(&s.encode()).unwrap().revision, 5);
        for role in [1, 2, 4] {
            let result = s.list(role).unwrap();
            assert!(!result.contains("test-only"));
            assert_eq!(result.contains(ID), role & mask != 0);
            assert_eq!(s.find(role, ID).is_some(), role & mask != 0);
        }
        assert!(s.list(3).is_none());
        assert!(s.find(0, ID).is_none());
        s.entries.clear();
        assert!(s.find(1, ID).is_none());
    }
}
#[test]
fn malformed_or_duplicate_records_fail_closed() {
    for bad in ["", "a@", "@b", "a@b\nc", "x|z@d", "x\ty@b"] {
        assert!(!store::valid_email(bad));
    }
    let row = format!(r#"{{"id":"{ID}","email":"a@b","services":1,"refresh":"test-only"}}"#);
    assert!(Store::parse(&format!("1\n{row}\n{row}")).is_none());
    assert!(Store::parse("1\n{}").is_none());
}
thread_local! {static PAGES:std::cell::RefCell<std::collections::VecDeque<String>>=Default::default();}
pub fn request_with_headers(
    url: &str,
    method: &str,
    _: &[u8],
    _: &str,
    headers: &str,
) -> Option<Vec<u8>> {
    assert!(url.starts_with("https://graph.microsoft.com/v1.0/"));
    assert_eq!(method, "GET");
    assert!(headers.contains("Bearer fixture"));
    PAGES.with(|q| q.borrow_mut().pop_front().map(String::into_bytes))
}
pub fn last_status() -> u32 {
    200
}
const EVENT: &str = r#"{"value":[{"id":"a","subject":"Review","isAllDay":false,"start":{"dateTime":"2026-03-01T10:00:00.0000000","timeZone":"UTC"},"end":{"dateTime":"2026-03-01T11:00:00","timeZone":"UTC"}}]}"#;
#[test]
fn graph_pages_are_all_or_nothing() {
    let first = r#"{"value":[{"isCancelled":true}],"@odata.nextLink":"https://graph.microsoft.com/v1.0/me/calendar/calendarView?page=2"}"#;
    PAGES.with(|q| q.borrow_mut().extend([first.into(), EVENT.into()]));
    let items = graph::fetch(9, Tz(timezone::Zone::parse("UTC0").unwrap()), 20200, "fixture").unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Review");
    assert_eq!(items[0].end - items[0].start, 60);
    for bad in [
        first.replace("graph.microsoft.com", "example.invalid"),
        EVENT.replace("11:00:00", "11:00:87"),
        EVENT.replace("10:00:00", "10:00:00!"),
        first.into(),
    ] {
        PAGES.with(|q| q.borrow_mut().push_back(bad));
        assert!(graph::fetch(9, Tz(timezone::Zone::parse("UTC0").unwrap()), 20200, "fixture").is_err());
    }
}
