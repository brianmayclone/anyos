//! Synchronous work for the Store's background worker. Keep only a small
//! process-local cache of validated entries, never queries or executable files.
use crate::{bundled, microsoft, store_http, Product};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use anyos_std::{json::Value, sys::uptime_ms};
use core::{
    ptr,
    sync::atomic::{AtomicPtr, Ordering},
};

const CANCELLED: &str = "Search cancelled";
const OFFLINE: &str = "Microsoft Store unavailable";
const INVALID: &str = "Invalid catalog request";
const LIMIT: u32 = 25_000;
const LIFETIME: u32 = 300_000;

struct Entry {
    product: Product,
    market: String,
    time: u32,
}

type Entries = Vec<Entry>;
static CACHE: AtomicPtr<Entries> = AtomicPtr::new(ptr::null_mut());

fn cached<T>(work: impl FnOnce(&mut Entries) -> T) -> T {
    // Swap transfers exclusive ownership. A concurrent miss may replace
    // the cache but never blocks installation or waits on the network.
    let old = CACHE.swap(ptr::null_mut(), Ordering::AcqRel);
    let mut entries = if old.is_null() {
        Box::new(Vec::new())
    } else {
        unsafe { Box::from_raw(old) }
    };
    let now = uptime_ms();
    entries.retain(|e| now.wrapping_sub(e.time) < LIFETIME);
    let answer = work(&mut entries);
    let replaced = CACHE.swap(Box::into_raw(entries), Ordering::AcqRel);
    if !replaced.is_null() {
        unsafe { drop(Box::from_raw(replaced)) };
    }
    answer
}

fn remember(entries: &mut Entries, market: &str, product: &Product, time: u32) {
    entries.retain(|e| e.market != market || e.product.id != product.id);
    if entries.len() >= 24 {
        entries.remove(0);
    }
    entries.push(Entry {
        market: market.into(),
        product: product.clone(),
        time,
    });
}

fn lookup(
    id: &str,
    market: &str,
    wanted: fn() -> bool,
    budget: u32,
) -> Result<Option<Product>, &'static str> {
    if !wanted() {
        return Err(CANCELLED);
    }
    if !microsoft::valid_id(id) || !microsoft::valid_market(market) {
        return Err(INVALID);
    }
    if let Some(value) = cached(|entries| {
        entries
            .iter()
            .find(|e| e.market == market && e.product.id == id)
            .map(|e| e.product.clone())
    }) {
        return Ok(Some(value));
    }
    let path = format!("packageManifests/{id}?Market={market}");
    let bytes = store_http::catalog(&path, None, 512 * 1024, budget, wanted);
    if !wanted() {
        return Err(CANCELLED);
    }
    // Skip an oversized listing like other unsupported metadata. A retry
    // cannot make that product fit the parser's limits.
    let store_http::Response::Complete(bytes) = bytes.ok_or(OFFLINE)? else {
        return Ok(None);
    };
    let Some(value) = microsoft::manifest(id, market, &bytes) else {
        return Ok(None);
    };
    cached(|entries| remember(entries, market, &value, uptime_ms()));
    Ok(Some(value))
}

pub fn product(id: &str, market: &str, wanted: fn() -> bool) -> Result<Product, &'static str> {
    if !wanted() {
        return Err(CANCELLED);
    }
    if id.contains('.') {
        return bundled().into_iter().find(|p| p.id == id).ok_or(INVALID);
    }
    lookup(id, market, wanted, LIMIT)?.ok_or("Product unavailable")
}

fn request(query: &str, market: &str) -> Result<String, &'static str> {
    let query = query.trim();
    if query.is_empty()
        || query.len() > 256
        || query.chars().any(char::is_control)
        || !microsoft::valid_market(market)
    {
        return Err(INVALID);
    }
    let keyword = Value::String(query.into()).to_json_string();
    Ok(format!(
        r#"{{"Query":{{"KeyWord":{keyword},"MatchType":"Substring"}},"Filters":[{{"PackageMatchField":"Market","RequestMatch":{{"KeyWord":"{market}","MatchType":"CaseInsensitive"}}}}],"MaximumResults":5}}"#
    ))
}

/// Call only after explicit submission and if online search is enabled.
/// Local results come from bundled() even when this operation fails.
pub fn search(
    query: &str,
    market: &str,
    wanted: fn() -> bool,
) -> Result<Vec<Product>, &'static str> {
    let body = request(query, market)?;
    if !wanted() {
        return Err(CANCELLED);
    }
    let start = uptime_ms();
    let rows = store_http::catalog("manifestSearch", Some(&body), 128 * 1024, LIMIT, wanted);
    if !wanted() {
        return Err(CANCELLED);
    }
    let store_http::Response::Complete(rows) = rows.ok_or(OFFLINE)? else {
        return Err("Invalid search response");
    };
    let ids = microsoft::search(&rows).ok_or("Invalid search response")?;
    let mut products = Vec::new();
    let mut unavailable = false;
    for id in ids {
        let remaining = LIMIT.saturating_sub(uptime_ms().wrapping_sub(start));
        if remaining == 0 {
            unavailable = true;
            break;
        }
        match lookup(&id, market, wanted, remaining) {
            Ok(Some(p)) => products.push(p),
            Ok(None) => (),
            Err(CANCELLED) => return Err(CANCELLED),
            Err(_) => unavailable = true,
        }
    }
    if !wanted() {
        return Err(CANCELLED);
    }
    if products.is_empty() && unavailable {
        return Err(OFFLINE);
    }
    products.sort_by_key(|p: &Product| p.installer.is_none());
    Ok(products)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_quotes_the_keyword_and_restricts_market() {
        let input = r#"test" / \ "Filters"#;
        let json = Value::parse(&request(input, "DE").unwrap()).unwrap();
        assert_eq!(json["Query"]["KeyWord"].as_str(), Some(input));
        for (q, m) in [("", "DE"), ("a\nb", "DE"), ("x", "DE/"), ("x", "de")] {
            assert!(request(q, m).is_err());
        }
        assert!(request(&"a".repeat(257), "DE").is_err());
    }
    #[test]
    fn offline_and_cancelled_requests_do_not_need_a_connection() {
        assert_eq!(search("test", "DE", || false).unwrap_err(), CANCELLED);
        assert!(product("bad/id", "DE", || true).is_err());
        let p = bundled().remove(0);
        assert_eq!(product(&p.id, "DE", || true).unwrap().source, "winget");
    }

    #[test]
    fn updates_do_not_displace_another_market() {
        let mut entries = Vec::new();
        let mut p = Product {
            id: "XP000000000001".into(),
            version: "1".into(),
            ..Product::default()
        };
        remember(&mut entries, "US", &p, 1);
        remember(&mut entries, "DE", &p, 2);
        p.version = "2".into();
        remember(&mut entries, "DE", &p, 3);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].product.version, "1");
        assert_eq!(entries[1].product.version, "2");
        for index in 0..30 {
            p.id = format!("XP{index:012}");
            remember(&mut entries, "DE", &p, 4);
        }
        assert_eq!(entries.len(), 24);
    }
}
