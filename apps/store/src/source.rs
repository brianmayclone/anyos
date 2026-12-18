//! Store mirrors supply data only. Keep the executable and all wget flags
//! outside both the configuration file and the catalog format.
use alloc::{format, string::String};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source<'a> {
    Mirror(&'a str),
    Github,
}

pub fn source(config: &str) -> Option<Source<'_>> {
    let mut lines = config
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'));
    let Some(url) = lines.next() else {
        return Some(Source::Github);
    };
    if lines.next().is_some() || url.len() > 120 {
        return None;
    }
    let base = url.strip_suffix('/').unwrap_or(url);
    let mut parts = base.strip_prefix("https://")?.split('/');
    let host = parts.next()?;
    if host.split('.').any(|s| {
        s.is_empty()
            || s.starts_with('-')
            || s.ends_with('-')
            || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) || parts.any(|s| {
        matches!(s, "" | "." | "..")
            || !s
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    }) {
        return None;
    }
    Some(Source::Mirror(base))
}

impl Source<'_> {
    pub fn url(self, version: &str, filename: &str, fallback: bool) -> Option<String> {
        match self {
            Self::Mirror(_) if fallback => None,
            Self::Mirror(base) => Some(format!("{base}/v{version}/{filename}")),
            Self::Github => {
                let revision = if fallback {
                    String::from("main")
                } else {
                    format!("v{version}")
                };
                Some(format!("https://raw.githubusercontent.com/brianmayclone/anyos/{revision}/apps/store/{filename}"))
            }
        }
    }
}
