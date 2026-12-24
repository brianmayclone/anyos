//! GNU tar metadata applies to exactly one following entry. Expand it before
//! the case-collision check, staging, hardlink lookup and manifest creation.
use alloc::{string::String, vec::Vec};
use libzip::tar::TarReader;

pub(crate) fn sanitize_tar_path(name: &str) -> Option<String> {
    let mut rel = name.trim_start_matches("./").trim_start_matches('/');
    while rel.starts_with("./") {
        rel = rel.trim_start_matches("./");
    }
    rel = rel.trim_end_matches('/');
    if rel.is_empty() || rel.contains("..") {
        return None;
    }
    Some(String::from(rel))
}

pub(crate) fn parse(bytes: Vec<u8>, root_len: usize) -> Option<TarReader> {
    let mut archive = TarReader::parse(bytes)?;
    let mut name = None;
    let mut target = None;
    for i in 0..archive.entries.len() {
        let kind = archive.entries[i].typeflag;
        if matches!(kind, b'L' | b'K') {
            let value = archive.entry_data(i)?.strip_suffix(&[0])?;
            if value.is_empty() || value.len() > 255 || value.iter().any(u8::is_ascii_control) {
                return None;
            }
            let slot = if kind == b'L' { &mut name } else { &mut target };
            if slot
                .replace(String::from(core::str::from_utf8(value).ok()?))
                .is_some()
            {
                return None;
            }
            continue;
        }
        let entry = &mut archive.entries[i];
        if !matches!(kind, 0 | b'0' | b'1' | b'2' | b'5' | b'7') || entry.size > u32::MAX as u64 {
            return None;
        }
        if let Some(full) = name.take() {
            let rel = sanitize_tar_path(&full)?;
            let suffix = if matches!(kind, 0 | b'0' | b'7') {
                ".lxe-tmp".len()
            } else {
                0
            };
            if root_len + 1 + rel.len() + suffix > 255 {
                return None;
            }
            entry.name = full;
            // A truncated legacy header may end at an interior slash.
            entry.is_dir = kind == b'5' || entry.name.ends_with('/');
        }
        if let Some(link) = target.take() {
            if !matches!(kind, b'1' | b'2') || (kind == b'1' && sanitize_tar_path(&link).is_none())
            {
                return None;
            }
            entry.link_name = link;
        }
        if entry.is_dir && entry.size != 0 || archive.entry_data(i).is_none() {
            return None;
        }
    }
    if name.is_some() || target.is_some() {
        return None;
    }
    archive
        .entries
        .retain(|e| !matches!(e.typeflag, b'L' | b'K'));
    Some(archive)
}

#[cfg(test)]
mod tests {
    use super::*;
    use libzip::tar::TarWriter;

    fn archive(rows: &[(u8, &str, &[u8])]) -> Vec<u8> {
        let mut writer = TarWriter::new();
        for (_, name, payload) in rows {
            writer.add_file(name, payload);
        }
        let mut bytes = writer.finish();
        let mut offset = 0;
        for &(kind, _, payload) in rows {
            let header = &mut bytes[offset..offset + 512];
            header[156] = kind;
            header[148..156].fill(b' ');
            let checksum: u32 = header.iter().map(|&b| u32::from(b)).sum();
            header[148..156].copy_from_slice(format!("{checksum:06o}\0 ").as_bytes());
            offset += 512 + payload.len().div_ceil(512) * 512;
        }
        bytes
    }

    #[test]
    fn gnu_name_and_link_apply_to_just_one_member() {
        let path = format!("./usr/share/icons/{}/source.svg\0", "long".repeat(26));
        let alias = path.replace("source", "alias");
        for kind in [b'1', b'2'] {
            let raw = archive(&[
                (b'L', "././@LongLink", path.as_bytes()),
                (b'0', "truncated/", b"image"),
                (b'K', "././@LongLink", path.as_bytes()),
                (b'L', "././@LongLink", alias.as_bytes()),
                (kind, "alias", b""),
                (b'0', "plain", b"next"),
            ]);
            let r = parse(raw, 24).unwrap();
            assert_eq!(r.entry_count(), 3);
            assert_eq!(r.entries[0].name, path.trim_end_matches('\0'));
            assert_eq!(r.entry_data(0), Some(&b"image"[..]));
            assert_eq!(r.entries[1].link_name, r.entries[0].name);
            assert_eq!(r.entries[1].name, alias.trim_end_matches('\0'));
            assert_eq!(r.entries[2].name, "plain");
            assert!(r.entries[2].link_name.is_empty());
            assert_eq!(r.entry_data(2), Some(&b"next"[..]));
        }
    }

    #[test]
    fn invalid_or_orphaned_metadata_never_falls_back_to_short_headers() {
        let meta = (b'L', "././@LongLink", &b"new\0"[..]);
        let file = (b'0', "short", &b"data"[..]);
        assert!(parse(archive(&[meta]), 24).is_none());
        assert!(parse(archive(&[meta, meta, file]), 24).is_none());
        assert!(parse(archive(&[(b'K', meta.1, meta.2), file]), 24).is_none());
        assert!(parse(archive(&[meta, file]), 245).is_none());
        for value in ["../other\0", "a\0b\0", "missing terminator", "\0"] {
            assert!(parse(archive(&[(b'L', meta.1, value.as_bytes()), file]), 24).is_none());
        }
    }
}
