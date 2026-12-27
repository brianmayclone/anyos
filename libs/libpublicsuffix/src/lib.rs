//! Which part of a host name one owner can register.
//!
//! `shop.example.co.uk` belongs to `example.co.uk`, and everybody can register
//! a name below `co.uk`. Browsers need this to decide who may share cookies.
//! The rules come from <https://publicsuffix.org>, see `update.py`.
#![no_std]

/// One rule per line, sorted by bytes.
const RULES: &str = include_str!("rules.txt");

/// Whether `rule` is in the list, with `mark` in front.
fn listed(mark: &str, rule: &str) -> bool {
    let bytes = RULES.as_bytes();
    let wanted = || mark.bytes().chain(rule.bytes().map(|b| b.to_ascii_lowercase()));
    let (mut low, mut high) = (0, bytes.len());
    while low < high {
        let middle = (low + high) / 2;
        let start = bytes[low..middle].iter().rposition(|&b| b == b'\n').map_or(low, |at| low + at + 1);
        let end = bytes[start..].iter().position(|&b| b == b'\n').map_or(bytes.len(), |at| start + at);
        match bytes[start..end].iter().copied().cmp(wanted()) {
            core::cmp::Ordering::Equal => return true,
            core::cmp::Ordering::Less => low = end + 1,
            core::cmp::Ordering::Greater => high = start,
        }
    }
    false
}

/// Where the labels of `host` start, from the last one to the first.
fn starts(host: &str) -> impl Iterator<Item = usize> + '_ {
    host.rmatch_indices('.').map(|(at, _)| at + 1).chain(core::iter::once(0))
}

fn is_name(host: &str) -> bool {
    let last = host.rsplit('.').next().unwrap_or("");
    host.len() <= 253
        && !last.bytes().all(|b| b.is_ascii_digit())
        && host.split('.').all(|label| {
            !label.is_empty() && label.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
}

/// The part of `host` below which anybody can register names. None for
/// addresses and for what is no host name.
pub fn public_suffix(host: &str) -> Option<&str> {
    if !is_name(host) {
        return None;
    }
    // Without a rule the last label counts.
    let mut suffix = starts(host).next()?;
    let mut outer = None;
    for start in starts(host) {
        let name = &host[start..];
        if let Some(outer) = outer {
            if listed("!", name) {
                return Some(&host[outer..]);
            }
            if listed("*.", &host[outer..]) {
                suffix = start;
            }
        }
        if listed("", name) {
            suffix = start;
        }
        outer = Some(start);
    }
    Some(&host[suffix..])
}

/// The public suffix of `host` and one label more. None if `host` is a public
/// suffix itself, an address or no host name.
pub fn registrable_domain(host: &str) -> Option<&str> {
    let suffix = public_suffix(host)?;
    let before = host.strip_suffix(suffix)?.strip_suffix('.')?;
    let start = before.rfind('.').map_or(0, |at| at + 1);
    Some(&host[start..])
}

/// Whether two hosts belong to the same site.
pub fn same_site(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
        || match (registrable_domain(one), registrable_domain(other)) {
            (Some(one), Some(other)) => one.eq_ignore_ascii_case(other),
            _ => false,
        }
}
