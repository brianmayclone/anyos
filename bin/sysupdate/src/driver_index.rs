//! Strict signed catalog. Only a digest is used to construct asset names.
#[cfg(test)]
extern crate alloc;
use alloc::collections::BTreeSet;

const BAD: &str = "manifest";
pub const MAX_PACKAGE: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Package<'a> {
    pub digest: &'a str,
    pub size: usize,
    pub info: usize,
}

pub fn hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

pub fn find<'a>(
    data: &'a [u8],
    version: &str,
    id: &str,
) -> Result<Option<Package<'a>>, &'static str> {
    let mut lines = core::str::from_utf8(data).map_err(|_| BAD)?.lines();
    if lines.next() != Some("anyOS-drivers-v1 x86_64 kdrv2") || lines.next() != Some(version) {
        return Err(BAD);
    }
    let mut found = None;
    let mut ids = BTreeSet::new();
    for line in lines {
        let mut fields = line.split(' ');
        let pci = fields.next().ok_or(BAD)?;
        let digest = fields.next().ok_or(BAD)?;
        let size: usize = fields.next().ok_or(BAD)?.parse().map_err(|_| BAD)?;
        let info: usize = fields.next().ok_or(BAD)?.parse().map_err(|_| BAD)?;
        if fields.next().is_some()
            || !hex(pci, 8)
            || !hex(digest, 64)
            || !ids.insert(pci)
            || !(1..=16384).contains(&info)
            || size <= info
            || size > MAX_PACKAGE
        {
            return Err(BAD);
        }
        if pci == id {
            found = Some(Package { digest, size, info });
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;
    #[test]
    fn exact_match_and_strict_catalog() {
        let head = "anyOS-drivers-v1 x86_64 kdrv2\n0.4.2774\n";
        let sha = "a".repeat(64);
        let row = format!("1b360005 {sha} 4200 104\n");
        let text = format!("{head}{row}");
        let query = |s: &str| find(s.as_bytes(), "0.4.2774", "1b360005").map(|x| x.map(|p| p.info));
        assert_eq!(query(&text), Ok(Some(104)));
        assert_eq!(query(&text.replace("1b360005", "1b360004")), Ok(None));
        for bad in [
            format!("{text}{row}"),
            text.replace("kdrv2", "kdrv1"),
            text.replace("2774", "2775"),
            text.replace("x86_64", "i386"),
            text.replace(&sha, "../path"),
            text.replace("4200", "104"),
            text.replace("4200", "99999999"),
            text.replace("104", "0"),
            format!("{text}x"),
        ] {
            assert_eq!(query(&bad), Err(BAD));
        }
    }
}
