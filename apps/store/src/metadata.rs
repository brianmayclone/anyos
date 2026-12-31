//! Offline details for a single Store edition. The package index and action
//! handlers never consult this optional display data. Images stay remote until
//! the detail view requests them.
use crate::identity::Platform;
use alloc::{string::String, vec, vec::Vec};

#[path = "metadata/editorial.rs"]
mod editorial;

#[derive(Clone, Debug, Default)]
pub struct Metadata {
    pub publisher: String,
    pub website: String,
    pub version: String,
    pub download: u64,
    pub installed: u64,
    pub license: String,
    pub description: String,
    pub screenshots: Vec<String>,
    pub privacy: String,
    pub estimate: bool,
}

pub fn lookup(platform: Platform, id: &str, lang: &str) -> Metadata {
    let lang = lang.split(['-', '_']).next().unwrap_or("en");
    match platform {
        Platform::Native => editorial::native(id, lang),
        Platform::Mac => editorial::mac(id, lang),
        Platform::Linux => load("/System/share/store/details-linux.tsv", id, lang),
        Platform::Android => load("/System/share/store/details-android.tsv", id, lang),
        Platform::Windows => None,
    }
    .unwrap_or_default()
}

#[cfg(not(test))]
fn load(path: &str, id: &str, lang: &str) -> Option<Metadata> {
    use anyos_std::fs::{self, Read};
    let mut stat = [0; 7];
    if fs::lstat(path, &mut stat) != 0 || stat[0] != 0 || stat[2] & 1 != 0 {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let info = file.metadata().ok()?;
    if info[0] != 0 {
        return None;
    }
    search(info[1] as usize, id, lang, |offset, mut buf| {
        if fs::lseek(file.fd(), offset as i32, 0) != offset as u32 {
            return None;
        }
        while !buf.is_empty() {
            let count = file.read(buf).ok()?;
            if count == 0 {
                return None;
            }
            buf = buf.get_mut(count..)?;
        }
        Some(())
    })
}

#[cfg(test)]
fn load(_: &str, _: &str, _: &str) -> Option<Metadata> {
    None
}

const MAX_ROW: usize = 4096;
const MAX_FILE: usize = 16 * 1024 * 1024;

// The generator sorts by ID. Find the first matching row without assuming
// language order. Read only a bounded window around each byte midpoint.
fn search(
    size: usize,
    id: &str,
    lang: &str,
    mut read: impl FnMut(usize, &mut [u8]) -> Option<()>,
) -> Option<Metadata> {
    if size == 0 || size > MAX_FILE || id.is_empty() || id.len() > 256 {
        return None;
    }
    let mut buf = vec![0; MAX_ROW * 2];
    let (mut lo, mut hi) = (0, size);
    while lo < hi {
        let middle = lo + (hi - lo) / 2;
        let start = middle.saturating_sub(MAX_ROW).max(lo);
        let chunk = &mut buf[..(hi - start).min(MAX_ROW * 2)];
        read(start, chunk)?;
        let at = middle - start;
        let left = chunk[..at]
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |i| i + 1);
        let right = at + chunk[at..].iter().position(|b| *b == b'\n')?;
        if right - left > MAX_ROW || (left == 0 && start != lo) {
            return None;
        }
        let key = chunk[left..right].split(|b| *b == b'\t').next()?;
        if key < id.as_bytes() {
            lo = start + right + 1;
        } else {
            hi = start + left;
        }
    }

    let mut english = None;
    for _ in 0..8 {
        if lo == size {
            break;
        }
        let chunk = &mut buf[..(size - lo).min(MAX_ROW + 1)];
        read(lo, chunk)?;
        let end = chunk.iter().position(|b| *b == b'\n')?;
        let row = core::str::from_utf8(&chunk[..end]).ok()?;
        let (key, values) = row.split_once('\t')?;
        if key != id {
            break;
        }
        if let Some((locale, data)) = parse(values) {
            if locale == lang {
                return Some(data);
            }
            if locale == "en" && english.is_none() {
                english = Some(data);
            }
        }
        lo += end + 1;
    }
    english
}

fn url(value: &str, image: bool) -> bool {
    if value.len() > 512
        || !value
            .bytes()
            .all(|c| c.is_ascii_graphic() && !b"\\<>\"".contains(&c))
    {
        return false;
    }
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("");
    if image {
        return matches!(
            host,
            "appstream.debian.org" | "screenshots.debian.net" | "f-droid.org"
        ) && rest.len() > host.len() + 1;
    }
    let host = host.strip_suffix(":443").unwrap_or(host);
    host.contains('.')
        && host.split('.').all(|part| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn parse(fields: &str) -> Option<(&str, Metadata)> {
    let mut parts = fields.split('\t');
    let mut field = |limit| {
        parts.next().filter(|s| {
            s.len() <= limit
                && !s.chars().any(|c| {
                    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                })
        })
    };
    let size = |s: &str| {
        if s.is_empty() {
            Some(0)
        } else {
            s.parse::<u64>().ok().filter(|n| *n <= 1 << 40)
        }
    };
    let publisher = field(256)?.into();
    let link = field(512)?;
    let website = if url(link, false) {
        link.into()
    } else {
        String::new()
    };
    let version = field(128)?.into();
    let download = size(field(16)?)?;
    let installed = size(field(16)?)?;
    let license = field(256)?.into();
    let description = field(3072)?.replace("\\n", "\n");
    let screenshots = field(2051)?
        .split_ascii_whitespace()
        .filter(|s| url(s, true))
        .take(4)
        .map(String::from)
        .collect();
    let privacy = field(2048)?.into();
    let locale = field(16)?;
    let estimate = match parts.next() {
        Some("estimate") => true,
        None | Some("") => false,
        _ => return None,
    };
    if parts.next().is_some() {
        return None;
    }
    Some((
        locale,
        Metadata {
            publisher,
            website,
            version,
            download,
            installed,
            license,
            description,
            screenshots,
            privacy,
            estimate,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    fn find(rows: &str, id: &str, lang: &str) -> Option<Metadata> {
        search(rows.len(), id, lang, |start, dest| {
            dest.copy_from_slice(&rows.as_bytes()[start..start + dest.len()]);
            Some(())
        })
    }

    #[test]
    fn language_order_and_bounded_table_reads() {
        let mut rows = String::new();
        for n in 0..300 {
            for lang in ["en", "de"] {
                rows.push_str(&format!("{n:03}\tPublisher\thttps://example.org/\t2.1\t12\t20\tMIT\t{lang}\\n{n}\t\t\t{lang}\testimate\n"));
            }
        }
        for n in 0..300 {
            let id = format!("{n:03}");
            let data = find(&rows, &id, "de").unwrap();
            assert_eq!(data.description, format!("de\n{n}"));
            assert!(data.estimate);
            assert_eq!((data.download, data.installed), (12, 20));
            assert_eq!(
                find(&rows, &id, "fr").unwrap().description,
                format!("en\n{n}")
            );
        }
        assert!(find(&rows, "300", "de").is_none());
        assert!(find(&rows, "0000", "en").is_none());
        assert!(search(MAX_FILE + 1, "app", "en", |_, _| panic!()).is_none());
        assert!(find(&"x".repeat(MAX_ROW + 1), "x", "en").is_none());
    }

    #[test]
    fn bundled_tables_follow_the_reader_contract() {
        for table in [
            include_str!("../details-linux.tsv"),
            include_str!("../details-android.tsv"),
        ] {
            let mut previous = "";
            for row in table.lines() {
                let (id, fields) = row.split_once('\t').unwrap();
                assert!(id >= previous && row.len() < MAX_ROW);
                assert!(parse(fields).is_some(), "{id}");
                previous = id;
            }
            assert!(find(table, previous, "en").is_some());
        }
        let firefox = find(include_str!("../details-linux.tsv"), "firefox-esr", "de").unwrap();
        assert_eq!(firefox.publisher, "Mozilla");
        assert!(firefox.description.contains('\n') && firefox.download > 0);
    }

    #[test]
    fn unsafe_images_are_omitted_without_reordering_the_rest() {
        let data = parse("Name\thttps://example.org@bad.org/\t1\t1\t\tMIT\tHi\thttps://f-droid.org/a http://f-droid.org/b https://f-droid.org.evil/x https://appstream.debian.org/c\tCamera\ten").unwrap().1;
        assert!(data.website.is_empty());
        assert_eq!(
            data.screenshots,
            ["https://f-droid.org/a", "https://appstream.debian.org/c"]
        );
        assert_eq!(data.privacy, "Camera");
        assert!(parse("Bad\u{202e}Name\t\t1\t1\t\tMIT\tHi\t\t\ten").is_none());
    }
}
