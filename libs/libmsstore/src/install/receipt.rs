// SPDX-License-Identifier: MIT
// A receipt is data only. Keep the product snapshot and both discovery
// entries, including the original command strings, without interpreting them.
use alloc::{string::String, vec::Vec};
use core::{convert::TryInto, str};

use super::discover::Entry;
use crate::{Installer, Product};

pub(super) struct Receipt {
    pub product: Product,
    pub menu: Entry,
    pub registration: Entry,
}

const LIMIT: usize = 128 * 1024;
// Bound the in-memory list even when the file contains only empty strings.
const MAX_SCREENSHOTS: usize = 1024;
// Version 1. Integers are little-endian, strings have a u32 byte length,
// and the screenshot list starts with a u32 element count.
const HEADER: &[u8] = b"MSSTORE\x01";

// Version 2 adds the selected installer’s AppsAndFeatures entry. Continue
// writing the original format for packages without that information.
const REGISTERED: &[u8] = b"MSSTORE\x02";

struct Writer(Vec<u8>);

impl Writer {
    fn bytes(&mut self, data: &[u8]) -> Option<()> {
        if data.len() > LIMIT - self.0.len() {
            return None;
        }
        self.0.extend_from_slice(data);
        Some(())
    }

    fn text(&mut self, text: &str) -> Option<()> {
        let n: u32 = text.len().try_into().ok()?;
        self.bytes(&n.to_le_bytes())?;
        self.bytes(text.as_bytes())
    }

    fn entry(&mut self, e: &Entry) -> Option<()> {
        self.text(&e.name)?;
        self.text(&e.publisher)?;
        self.text(&e.version)?;
        self.text(&e.bundle)?;
        self.text(&e.target)?;
        self.text(&e.uninstall)?;
        self.text(&e.quiet)?;
        self.text(&e.key)
    }
}

pub(super) fn encode(r: &Receipt) -> Option<Vec<u8>> {
    let p = &r.product;
    if p.screenshots.len() > MAX_SCREENSHOTS {
        return None;
    }
    let mut w = Writer(Vec::new());
    let metadata = p.installer.as_ref().and_then(|i| i.registration.as_ref());
    w.bytes(if metadata.is_some() {
        REGISTERED
    } else {
        HEADER
    })?;
    w.text(&p.source)?;
    w.text(&p.id)?;
    w.text(&p.name)?;
    w.text(&p.publisher)?;
    w.text(&p.description)?;
    w.text(&p.license)?;
    w.text(&p.version)?;
    w.text(&p.website)?;
    w.text(&p.category)?;
    w.bytes(&(p.screenshots.len() as u32).to_le_bytes())?;
    for url in &p.screenshots {
        w.text(url)?;
    }
    w.bytes(&p.size.to_le_bytes())?;
    if let Some(i) = &p.installer {
        w.bytes(&[1])?;
        w.text(&i.url)?;
        w.text(&i.sha256)?;
        w.text(&i.kind)?;
        w.text(&i.arch)?;
        w.text(&i.scope)?;
        w.text(&i.silent)?;
        w.text(&i.locale)?;
    } else {
        w.bytes(&[0])?;
    }
    if let Some(reg) = metadata {
        w.text(&reg.name)?;
        w.text(&reg.version)?;
        w.text(&reg.publisher)?;
        w.text(&reg.code)?;
    }
    w.entry(&r.menu)?;
    w.entry(&r.registration)?;
    Some(w.0)
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let data = self.0.get(..n)?;
        self.0 = &self.0[n..];
        Some(data)
    }

    fn count(&mut self) -> Option<usize> {
        Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?) as usize)
    }

    fn text(&mut self) -> Option<String> {
        let n = self.count()?;
        Some(String::from(str::from_utf8(self.bytes(n)?).ok()?))
    }

    fn entry(&mut self) -> Option<Entry> {
        Some(Entry {
            name: self.text()?,
            publisher: self.text()?,
            version: self.text()?,
            bundle: self.text()?,
            target: self.text()?,
            uninstall: self.text()?,
            quiet: self.text()?,
            key: self.text()?,
        })
    }
}

pub(super) fn decode(b: &[u8]) -> Option<Receipt> {
    if b.len() > LIMIT {
        return None;
    }
    let registered = b.starts_with(REGISTERED);
    let mut rd = Reader(b.strip_prefix(if registered { REGISTERED } else { HEADER })?);
    let mut product = Product {
        source: rd.text()?,
        id: rd.text()?,
        name: rd.text()?,
        publisher: rd.text()?,
        description: rd.text()?,
        license: rd.text()?,
        version: rd.text()?,
        website: rd.text()?,
        category: rd.text()?,
        ..Product::default()
    };
    let count = rd.count()?;
    if count > MAX_SCREENSHOTS {
        return None;
    }
    for _ in 0..count {
        product.screenshots.push(rd.text()?);
    }
    product.size = u64::from_le_bytes(rd.bytes(8)?.try_into().ok()?);
    product.installer = match rd.bytes(1)? {
        [0] => None,
        [1] => Some(Installer {
            url: rd.text()?,
            sha256: rd.text()?,
            kind: rd.text()?,
            arch: rd.text()?,
            scope: rd.text()?,
            silent: rd.text()?,
            locale: rd.text()?,
            registration: None,
        }),
        _ => return None,
    };
    if registered {
        product.installer.as_mut()?.registration = Some(crate::Registration {
            name: rd.text()?,
            version: rd.text()?,
            publisher: rd.text()?,
            code: rd.text()?,
        });
    }
    let menu = rd.entry()?;
    let registration = rd.entry()?;
    if !rd.0.is_empty() {
        return None;
    }
    Some(Receipt {
        product,
        menu,
        registration,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Receipt {
        let menu = Entry {
            name: "Menü".into(),
            publisher: "Editor".into(),
            version: "2.0".into(),
            bundle: "Example.app".into(),
            target: r"C:\Program Files\Example.exe".into(),
            uninstall: r#""C:\Program Files\Remove.exe" /u"#.into(),
            quiet: "/quiet".into(),
            key: "HKCU".into(),
        };
        let mut registration = menu.clone();
        registration.name = "Registration".into();
        registration.target.clear();
        let product = Product {
            source: "catalog".into(),
            id: "123".into(),
            name: "🖋".into(),
            publisher: "Publisher".into(),
            description: "line one\nline two".into(),
            license: "MIT".into(),
            version: "1.0".into(),
            website: "https://example.org".into(),
            category: "Tools".into(),
            screenshots: alloc::vec!["first".into(), "".into(), "last".into()],
            size: u64::MAX,
            installer: Some(Installer {
                url: "download".into(),
                sha256: "ab".repeat(32),
                kind: "msi".into(),
                arch: "x86".into(),
                scope: "user".into(),
                silent: "/silent".into(),
                locale: "de-DE".into(),
                registration: None,
            }),
        };
        Receipt {
            product,
            menu,
            registration,
        }
    }

    #[test]
    fn installer_registration_survives_reload() {
        let mut r = sample();
        assert!(encode(&r).unwrap().starts_with(HEADER));
        r.product.installer.as_mut().unwrap().registration = Some(crate::Registration {
            name: "Viewer 1.0".into(),
            publisher: "Viewer Team".into(),
            version: "1.0".into(),
            code: "Viewer_is1".into(),
        });
        let bytes = encode(&r).unwrap();
        assert!(bytes.starts_with(REGISTERED));
        let copy = decode(&bytes).unwrap();
        assert_eq!(
            copy.product.installer.unwrap().registration,
            r.product.installer.unwrap().registration
        );
        for n in 0..bytes.len() {
            assert!(decode(&bytes[..n]).is_none());
        }
    }

    #[test]
    fn round_trip() {
        let mut r = sample();
        for _ in 0..2 {
            let bytes = encode(&r).unwrap();
            let copy = decode(&bytes).unwrap();
            assert_eq!(copy.menu, r.menu);
            assert_eq!(copy.registration, r.registration);
            assert_eq!(copy.product.screenshots, r.product.screenshots);
            assert_eq!(
                copy.product.installer.is_some(),
                r.product.installer.is_some()
            );
            assert_eq!(copy.product.size, u64::MAX);
            assert_eq!(encode(&copy).unwrap(), bytes);
            r.product.installer = None;
            r.product.screenshots.clear();
        }
    }

    #[test]
    fn reject_truncation_trailing_bytes_and_unknown_version() {
        let mut b = encode(&sample()).unwrap();
        for n in 0..b.len() {
            assert!(decode(&b[..n]).is_none());
        }
        b.push(0);
        assert!(decode(&b).is_none());
        b.pop();
        b[HEADER.len() - 1] = 3;
        assert!(decode(&b).is_none());
    }

    #[test]
    fn reject_bad_utf8_lengths_counts_and_tags() {
        let mut b = encode(&sample()).unwrap();
        let pos = HEADER.len();
        b[pos + 4] = 0xff;
        assert!(decode(&b).is_none());
        b[pos..pos + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode(&b).is_none());

        let mut r = sample();
        r.product = Product::default();
        let mut b = encode(&r).unwrap();
        let count = pos + 9 * 4;
        b[count + 4 + 8] = 2;
        assert!(decode(&b).is_none());
        b[count + 4 + 8] = 0;
        b[count..count + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode(&b).is_none());
        r.product.screenshots = alloc::vec![String::new(); MAX_SCREENSHOTS + 1];
        assert!(encode(&r).is_none());
    }

    #[test]
    fn exact_size_limit() {
        let mut r = sample();
        r.registration.key.clear();
        let available = LIMIT - encode(&r).unwrap().len();
        r.registration.key = "x".repeat(available);
        let mut b = encode(&r).unwrap();
        assert_eq!(b.len(), LIMIT);
        assert_eq!(decode(&b).unwrap().registration, r.registration);
        r.registration.key.push('x');
        assert!(encode(&r).is_none());
        let offset = LIMIT - available - 4;
        b[offset..offset + 4].copy_from_slice(&((available + 1) as u32).to_le_bytes());
        b.push(b'x');
        assert!(decode(&b).is_none());
    }
}
