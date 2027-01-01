//! The index and archives share one ordered list of system mirrors.
use alloc::{string::String, vec::Vec};
use anyos_std::{error::Error, fs};
use libhttpwire::url::Url;

pub const PATH: &str = "/System/etc/apkg/mirrors.conf";
pub const MAX_CONFIG: usize = 64 * 1024;
const DEFAULT: &str = "https://anyos-pkg.web.app";

pub fn base_url(base: &str) -> Option<Url> {
    if base.len() > 2048
        || !base
            .bytes()
            .all(|b| b.is_ascii_graphic() && !b"?#\\".contains(&b))
    {
        return None;
    }
    let url = Url::parse(base).ok()?;
    if !url.https
        || url.user.is_some()
        || base.split_once("://")?.1.split('/').next()?.ends_with(':')
        || !url.host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }
    Some(url)
}

pub fn configuration() -> Result<String, Error> {
    match crate::repository::protected(PATH, false) {
        Err(Error::NotFound) => Ok(String::new()),
        Ok(n) if n as usize <= MAX_CONFIG => fs::read_to_string(PATH),
        Ok(_) => Err(Error::InvalidInput),
        Err(e) => Err(e),
    }
}

/// Preserve mirror order for package failover. Only the first supplies the index.
pub fn sources() -> Result<Vec<String>, Error> {
    let config = configuration()?;
    let mut result: Vec<_> = config
        .lines()
        .map(str::trim)
        .filter_map(base_url)
        .map(|url| String::from(url.text().trim_end_matches('/')))
        .collect();
    if result.is_empty() {
        result.push(DEFAULT.into());
    }
    Ok(result)
}

/// Compute a change before opening the draft. A legacy entry can still be removed.
pub fn edit(old: &str, input: &str, add: bool) -> Result<Option<String>, &'static str> {
    if input.is_empty()
        || input.trim() != input
        || input.starts_with('#')
        || input.chars().any(char::is_control)
    {
        return Err("invalid mirror address");
    }
    let normalized = |s: &str| base_url(s).map(|u| String::from(u.text().trim_end_matches('/')));
    let target = normalized(input);
    let matches_target = |line: &str| {
        let line = line.trim();
        line == input || (target.is_some() && normalized(line) == target)
    };
    let found = old.lines().any(matches_target);
    if add && target.is_none() {
        return Err("expected an HTTPS mirror address");
    }
    if add == found {
        return Ok(None);
    }
    let mut result = String::new();
    if add {
        result.push_str(old);
        if !result.is_empty() && !result.ends_with('\n') {
            result.push('\n');
        }
        result.push_str(input);
        result.push('\n');
    } else {
        for line in old.split_inclusive('\n') {
            if !matches_target(line) {
                result.push_str(line);
            }
        }
    }
    if result.len() > MAX_CONFIG {
        return Err("package mirror configuration too large");
    }
    Ok(Some(result))
}
