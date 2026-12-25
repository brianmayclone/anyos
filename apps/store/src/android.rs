//! Data contract with the AXE catalog service. No commands or URLs in rows.
use alloc::{collections::BTreeSet, string::String, vec::Vec};

#[derive(Clone, Debug)]
pub struct Android {
    pub id: String,
    pub runnable: bool,
    /// Installed, and the catalog has a newer version.
    pub update: bool,
    /// Key of the catalog, see `libaxe::SOURCES`.
    pub source: &'static str,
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

/// The fixed name of a source. Anything else is refused.
fn source(key: &str) -> Option<&'static str> {
    if key == libaxe::UPSTREAM {
        return Some(libaxe::UPSTREAM);
    }
    libaxe::source(key).map(|s| s.key)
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
        let (present, update) = match parts.next()? {
            "2" => (true, true),
            other => (flag(other)?, false),
        };
        let runnable = flag(parts.next()?)?;
        let source = source(parts.next()?)?;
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
                update,
                source,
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
    let line = "org.example.App2\tExample\t1.2\tKöln\t1\t0\tfdroid\n";
    let rows = parse(line).unwrap();
    assert!(rows[0].4 && !rows[0].0.runnable);
    assert_eq!(rows[0].0.source, "fdroid");
    let release = line.trim_end().replace("fdroid", "upstream");
    assert_eq!(parse(&release).unwrap()[0].0.source, "upstream");
    assert!(parse(&(release + "\tmore")).is_none());
    assert!(parse(&line.replace("fdroid", "unknown")).is_none());
    assert!(parse(&line.repeat(2)).is_none());
    for id in ["--help", "../a.b", "a..b", "com.foo bar", "org.a;cmd", "a."] {
        assert!(parse(&line.replace("org.example.App2", id)).is_none());
    }
    assert!(!rows[0].0.update);
    let newer = line.replace("\t1\t0\t", "\t2\t0\t");
    let newer = parse(&newer).unwrap();
    assert!(newer[0].4 && newer[0].0.update);
    assert!(parse(&line.replace("\t1\t0\t", "\t3\t0\t")).is_none());
    assert!(parse(&line.replace("1\t0", "1\t2")).is_none());
    assert!(parse(&line.replace("Köln", "extra\tfield")).is_none());
}

#[derive(Clone)]
pub struct Icon {
    pub path: String,
    pub digest: String,
    pub size: u32,
    pub source: &'static str,
}

pub fn icon(line: &str) -> Option<(&str, Icon)> {
    let mut fields = line.split('\t');
    let id = fields.next()?;
    let path = fields.next()?;
    let digest = fields.next()?;
    let size = fields.next()?.parse::<u32>().ok()?;
    let source = libaxe::source(fields.next()?)?.key;
    let mut parts = path.strip_prefix('/')?.split('/');
    if fields.next().is_some()
        || !valid_id(id)
        || (parts.next()? != id && !libaxe::shared_icon(path, id))
        || !parts.all(|s| {
            !matches!(s, "" | "." | "..")
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.=".contains(&b))
        })
        || path.len() > 154
        || ![".png", ".jpg", ".jpeg"].iter().any(|end| path.ends_with(end))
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
            source,
        },
    ))
}

#[test]
fn artwork_stays_in_package_directory() {
    let row = alloc::format!(
        "org.app\t/org.app/en-US/icon_x=.png\t{}\t120\tizzy",
        "a".repeat(64)
    );
    assert!(icon(&row).is_some());
    assert!(icon(&row.replace(".png", ".jpg")).is_some());
    assert!(icon(&row.replace(".png", ".svg")).is_none());
    for bad in ["..", "x -o", "x?y", "%2e%2e", ""] {
        assert!(icon(&row.replace("en-US", bad)).is_none());
    }
    assert!(icon(&row.replace("/org.app", "/org.other")).is_none());
    let shared = |name: &str| row.replace("/org.app/en-US/icon_x=.png", name);
    assert!(icon(&shared("/icons/org.app.169.png")).is_some());
    for bad in ["/icons/org.other.169.png", "/icons/org.app..png", "/icons/org.app.1/2.png", "/icons/org.app.x.png"] {
        assert!(icon(&shared(bad)).is_none());
    }
    assert!(icon(&row.replace("120", "9999999")).is_none());
}

#[test]
fn hide_unsupported_preserves_runnable_experimental_apps() {
    let rows = parse("org.example.one\tOne\t1\tExample\t0\t1\tizzy\norg.example.two\tTwo\t1\tExample\t0\t0\tkde").unwrap();
    assert_eq!(rows.iter().filter(|row| row.0.visible(false)).count(), 2);
    assert!(rows[0].0.visible(true));
    assert!(!rows[1].0.visible(true));
}
