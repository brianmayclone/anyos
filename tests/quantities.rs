//! Sizes in the language of the user: rustc --test --edition=2021 tests/quantities.rs
extern crate alloc;
#[path = "../libs/stdlib/src/quantity.rs"]
mod quantity;
use quantity::{date, decimal, size, stored_time};

#[test]
fn dates() {
    assert_eq!(date(2026, 1, 3, "de"), "03.01.2026");
    assert_eq!(date(2026, 1, 3, "gsw"), "03.01.2026");
    assert_eq!(date(2026, 1, 3, "fr"), "03/01/2026");
    assert_eq!(date(2026, 1, 3, "en"), "2026-01-03");
    assert_eq!(date(2026, 1, 3, "xx"), "2026-01-03");
}

#[test]
fn stored_times() {
    assert_eq!(stored_time("2026-12-24 08:15:30", "de"), "24.12.2026 08:15");
    assert_eq!(stored_time("2026-12-24 08:15", "it"), "24/12/2026 08:15");
    assert_eq!(stored_time("2026-12-24 08:15:30", "en"), "2026-12-24 08:15");
    for other in ["", "2026-12-24", "24.12.2026 08:15", "Größe über alles ä"] {
        assert_eq!(stored_time(other, "de"), other);
    }
}

#[test]
fn sizes() {
    assert_eq!(size(0, "de"), "0 B");
    assert_eq!(size(1023, "de"), "1023 B");
    assert_eq!(size(1024, "de"), "1 KB");
    assert_eq!(size((1 << 20) - 1, "de"), "1023 KB");
    assert_eq!(size(256 << 20, "de"), "256,0 MB");
    assert_eq!(size(256 << 20, "en"), "256.0 MB");
    assert_eq!(size((3 << 30) + (1 << 29), "fr"), "3,5 GB");
    assert_eq!(size((1 << 30) - 1, "gsw"), "1023.9 MB");
    assert_eq!(size(u64::MAX, "en"), "16777215.9 TB");
}

#[test]
fn decimals() {
    assert_eq!((decimal(5, "de"), decimal(1234, "it"), decimal(10, "en")), ("0,5".into(), "123,4".into(), "1.0".into()));
}

#[path = "../libs/libanyui/src/sort_key.rs"]
mod sort_key;

#[test]
fn sizes_sort_by_their_value() {
    let mut cells: Vec<&[u8]> = vec![b"1,2 MB", b"", b"340 KB", b"1.1 GB", b"900 B", b"1,15 MB", b"12 KB", b"-3", b"50%"];
    cells.sort_by_key(|c| sort_key::sort_key(c));
    let cells: Vec<_> = cells.iter().map(|c| std::str::from_utf8(c).unwrap()).collect();
    assert_eq!(cells, ["", "-3", "50%", "900 B", "12 KB", "340 KB", "1,15 MB", "1,2 MB", "1.1 GB"]);
}

#[test]
fn polish_counts() {
    let files = |n, lang: &str| quantity::count_key(n, lang, "plik", "pliki", "plików");
    assert_eq!(files(1, "pl"), "plik");
    for n in [2, 3, 4, 22, 23, 24, 102, 122, 123, 124] {
        assert_eq!(files(n, "pl"), "pliki", "{n}");
    }
    for n in [0, 5, 10, 11, 12, 13, 14, 15, 21, 25, 101, 112, 113, 114, u64::MAX] {
        assert_eq!(files(n, "pl"), "plików", "{n}");
    }
    for lang in ["en", "de", "gsw", "fr", "it", "es", "xx"] {
        assert_eq!(files(1, lang), "plik");
        assert_eq!(files(22, lang), "plików");
    }
}

#[test]
fn polish_and_spanish_formats() {
    assert_eq!(stored_time("2026-01-03 08:15:30", "pl"), "03.01.2026 08:15");
    assert_eq!(stored_time("2026-01-03 08:15:30", "es"), "03/01/2026 08:15");
    for lang in ["pl", "es"] {
        assert_eq!(size(3 << 19, lang), "1,5 MB");
    }
}
