//! Data contract with the AXE catalog service. No commands or URLs in rows.
use alloc::{collections::BTreeSet, string::String, vec::Vec};

#[derive(Clone, Debug)]
pub struct Android {
    pub id: String,
    pub runnable: bool,
    pub upstream: bool,
}

impl Android {
    pub fn visible(&self, hide_unsupported: bool) -> bool {
        !hide_unsupported || self.runnable
    }
}

pub const MAX_BYTES: usize = 8 * 1024 * 1024;

pub fn valid_id(id: &str) -> bool {
    id.len() <= 220
        && id.contains('.')
        && id.split('.').all(|part| {
            let mut bytes = part.bytes();
            bytes.next().is_some_and(|c| c.is_ascii_alphabetic())
                && bytes.all(|c| c.is_ascii_alphanumeric() || c == b'_')
        })
}

pub fn parse(input: &str) -> Option<Vec<(Android, &str, &str, &str, bool)>> {
    if input.len() > MAX_BYTES {
        return None;
    }
    let mut ids = BTreeSet::new();
    let mut rows = Vec::new();
    for line in input.lines() {
        let mut parts = line.split('\t');
        let id = parts.next()?;
        let name = parts.next()?;
        let version = parts.next()?;
        let description = parts.next()?;
        let flag = |s| match s {
            "0" => Some(false),
            "1" => Some(true),
            _ => None,
        };
        let present = flag(parts.next()?)?;
        let runnable = flag(parts.next()?)?;
        let upstream = match parts.next() {
            None => false,
            Some("upstream") => true,
            _ => return None,
        };
        if parts.next().is_some()
            || !valid_id(id)
            || !ids.insert(id)
            || ids.len() > 20000
            || name.trim().is_empty()
            || name.len() > 256
            || version.len() > 128
            || description.len() > 1024
            || [name, version, description]
                .iter()
                .any(|s| s.chars().any(char::is_control))
        {
            return None;
        }
        rows.push((
            Android {
                id: id.into(),
                runnable,
                upstream,
            },
            name,
            version,
            description,
            present,
        ));
    }
    Some(rows)
}

#[test]
fn catalog_is_data_only() {
    let line = "org.example.App2\tExample\t1.2\tKöln\t1\t0\n";
    let rows = parse(line).unwrap();
    assert!(rows[0].4 && !rows[0].0.runnable);
    assert!(!rows[0].0.upstream);
    let release = String::from(line.trim_end()) + "\tupstream";
    assert!(parse(&release).unwrap()[0].0.upstream);
    assert!(parse(&(release + "\tmore")).is_none());
    assert!(parse(&line.replace("1\t0", "1\t0\tunknown")).is_none());
    assert!(parse(&line.repeat(2)).is_none());
    for id in ["--help", "../a.b", "a..b", "com.foo bar", "org.a;cmd", "a."] {
        assert!(parse(&line.replace("org.example.App2", id)).is_none());
    }
    assert!(parse(&line.replace("1\t0", "1\t2")).is_none());
    assert!(parse(&line.replace("Köln", "extra\tfield")).is_none());
}

#[derive(Clone)]
pub struct Icon {
    pub path: String,
    pub digest: String,
    pub size: u32,
}

pub fn icon(line: &str) -> Option<(&str, Icon)> {
    let mut fields = line.split('\t');
    let id = fields.next()?;
    let path = fields.next()?;
    let digest = fields.next()?;
    let size = fields.next()?.parse::<u32>().ok()?;
    let mut parts = path.strip_prefix('/')?.split('/');
    if fields.next().is_some()
        || !valid_id(id)
        || parts.next()? != id
        || !parts.all(|s| {
            !matches!(s, "" | "." | "..")
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.=".contains(&b))
        })
        || path.len() > 154
        || !path.ends_with(".png")
        || digest.len() != 64
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
        || !(1..=1048576).contains(&size)
    {
        return None;
    }
    Some((
        id,
        Icon {
            path: path.into(),
            digest: digest.into(),
            size,
        },
    ))
}

#[test]
fn artwork_stays_in_package_directory() {
    let row = alloc::format!(
        "org.app\t/org.app/en-US/icon_x=.png\t{}\t120",
        "a".repeat(64)
    );
    assert!(icon(&row).is_some());
    for bad in ["..", "x -o", "x?y", "%2e%2e", ""] {
        assert!(icon(&row.replace("en-US", bad)).is_none());
    }
    assert!(icon(&row.replace("/org.app", "/org.other")).is_none());
    assert!(icon(&row.replace("120", "9999999")).is_none());
}

#[test]
fn hide_unsupported_preserves_runnable_experimental_apps() {
    let rows = parse("org.example.one\tOne\t1\tExample\t0\t1\norg.example.two\tTwo\t1\tExample\t0\t0").unwrap();
    assert_eq!(rows.iter().filter(|row| row.0.visible(false)).count(), 2);
    assert!(rows[0].0.visible(true));
    assert!(!rows[1].0.visible(true));
}
