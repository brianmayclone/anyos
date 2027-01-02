//! Extract a reviewed data.tar.xz or data.tar.gz without giving external
//! archive tools access to the shared runtime. Keep only one decompressed XZ
//! block or gzip piece.
use alloc::string::String;
use libzip::{gzip::GzipReader, tar::TarEntry, xz::XzReader};

pub(crate) enum Data<'a> {
    Xz(XzReader<'a>),
    Gzip(GzipReader<'a>),
}

impl<'a> Data<'a> {
    fn open(deb: &'a [u8]) -> Option<Self> {
        if let Some(data) = ar_entry(deb, "data.tar.gz") {
            return GzipReader::new(data).map(Self::Gzip);
        }
        XzReader::new(ar_entry(deb, "data.tar.xz")?, 64 * 1024 * 1024).map(Self::Xz)
    }

    /// Returns at most `len` bytes, an empty slice at EOF or None on error.
    pub fn take(&mut self, len: usize) -> Option<&[u8]> {
        match self {
            Self::Xz(input) => input.take(len),
            Self::Gzip(input) => input.take(len),
        }
    }

    pub fn read_exact(&mut self, buf: &mut [u8]) -> Option<()> {
        match self {
            Self::Xz(input) => input.read_exact(buf),
            Self::Gzip(input) => input.read_exact(buf),
        }
    }
}

pub(crate) fn ar_header(header: &[u8]) -> Option<(&str, usize)> {
    let header = header.get(..60)?;
    if &header[58..] != b"`\n" {
        return None;
    }
    let name = core::str::from_utf8(&header[..16])
        .ok()?
        .trim()
        .trim_end_matches('/');
    let size = core::str::from_utf8(&header[48..58])
        .ok()?
        .trim()
        .parse::<usize>()
        .ok()?;
    Some((name, size))
}

pub(crate) fn ar_entry<'a>(data: &'a [u8], wanted: &str) -> Option<&'a [u8]> {
    let mut rest = data.strip_prefix(b"!<arch>\n")?;
    while let Some(header) = rest.get(..60) {
        let (name, size) = ar_header(header)?;
        rest = &rest[60..];
        if name == wanted {
            return rest.get(..size);
        }
        rest = rest.get(size.checked_add(size & 1)?..)?;
    }
    None
}

pub(crate) fn valid_path(name: &str) -> Option<&str> {
    let rel = name
        .strip_prefix("./")
        .unwrap_or(name)
        .trim_end_matches('/');
    if !rel.starts_with("usr/") && rel != "usr"
        || rel.contains(['\\', '\0', '\n', '\r'])
        || rel.split('/').any(|p| matches!(p, "" | "." | ".."))
    {
        return None;
    }
    Some(rel)
}

fn settings(name: &str) -> bool {
    name.starts_with("./etc/") && !name.split('/').any(|p| p == "..")
}

/// Consume exactly the entry size in the callback. These reviewed payloads
/// contain directories and regular files only, plus GNU long-name records.
pub(crate) fn visit(
    deb: &[u8],
    entry: impl FnMut(&str, &TarEntry, &mut Data<'_>) -> Option<()>,
) -> Option<()> {
    visit_data(deb, true, entry)
}

pub(crate) fn visit_data(
    deb: &[u8],
    vendor: bool,
    mut entry: impl FnMut(&str, &TarEntry, &mut Data<'_>) -> Option<()>,
) -> Option<()> {
    let mut input = Data::open(deb)?;
    let mut long_name = None::<String>;
    let mut long_link = None::<String>;
    let mut header = [0; 512];
    loop {
        input.read_exact(&mut header)?;
        if header.iter().all(|&b| b == 0) {
            if long_name.is_some() || long_link.is_some() {
                return None;
            }
            input.read_exact(&mut header)?;
            if header.iter().any(|&b| b != 0) {
                return None;
            }
            loop {
                let tail = input.take(65536)?;
                if tail.is_empty() {
                    return Some(());
                }
                if tail.iter().any(|&b| b != 0) {
                    return None;
                }
            }
        }
        let mut file = TarEntry::from_header(&header, 0)?;
        let size = usize::try_from(file.size).ok()?;
        match file.typeflag {
            b'L' | b'K' if (1..=4096).contains(&size) && (file.typeflag == b'L' || !vendor) => {
                let mut name = alloc::vec![0; size];
                input.read_exact(&mut name)?;
                if name.pop() != Some(0) {
                    return None;
                }
                let record = if file.typeflag == b'L' { &mut long_name } else { &mut long_link };
                if record.is_some() {
                    return None;
                }
                *record = Some(String::from_utf8(name).ok()?);
            }
            b'5' if size == 0 && file.name == "./" && long_name.is_none() => {}
            // Never install updater scripts or settings of the machine. The
            // CLI link is created and verified independently from the pinned
            // package metadata.
            b'5' if vendor && size == 0 && long_name.is_none() && settings(&file.name) => {}
            b'0' | 0
                if vendor && long_name.is_none() && settings(&file.name) && size <= 65536 =>
            {
                let mut skip = alloc::vec![0; size];
                input.read_exact(&mut skip)?;
            }
            b'2' if vendor
                && size == 0
                && long_name.is_none()
                && long_link.is_none()
                && file.name.starts_with("./usr/bin/") => {}
            b'2' if !vendor && size == 0 => {
                if let Some(target) = long_link.take() {
                    file.link_name = target;
                }
                let name = long_name.take().unwrap_or_else(|| file.name.clone());
                entry(valid_path(&name)?, &file, &mut input)?;
            }
            b'0' | 0 | b'5' if (file.typeflag != b'5' || size == 0) && long_link.is_none() => {
                let name = long_name.take().unwrap_or_else(|| file.name.clone());
                entry(valid_path(&name)?, &file, &mut input)?;
            }
            _ => return None,
        }
        input.read_exact(&mut header[..(512 - size % 512) % 512])?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_vendor_paths() {
        assert_eq!(valid_path("./usr/share/app/"), Some("usr/share/app"));
        for bad in [
            "/usr/bin",
            "usr/../etc",
            "usr//bin",
            "usr/./x",
            "usr/a\\b",
            "etc/passwd",
        ] {
            assert_eq!(valid_path(bad), None);
        }
    }

    #[cfg(feature = "host")]
    #[test]
    #[ignore = "requires a reviewed code.deb in LXE_VENDOR_DIR"]
    fn read_code_blocks() {
        read_blocks("code", 1000);
    }

    #[test]
    #[ignore = "requires a reviewed slack-desktop.deb in LXE_VENDOR_DIR"]
    fn read_slack_blocks() {
        read_blocks("slack-desktop", 40);
    }

    #[test]
    #[ignore = "requires a reviewed claude-desktop.deb in LXE_VENDOR_DIR"]
    fn read_claude_blocks() {
        read_blocks("claude-desktop", 100);
    }

    #[test]
    #[ignore = "requires a reviewed chatgpt.deb in LXE_VENDOR_DIR"]
    fn read_chatgpt_blocks() {
        read_blocks("chatgpt", 3000);
    }

    #[test]
    #[ignore = "requires a reviewed claude-code.deb in LXE_VENDOR_DIR"]
    fn read_claude_code_pieces() {
        read_blocks("claude-code", 1);
    }

    fn read_blocks(id: &str, minimum: usize) {
        use std::{fs, path::PathBuf};
        let dir = PathBuf::from(std::env::var_os("LXE_VENDOR_DIR").unwrap());
        let deb = fs::read(dir.join(alloc::format!("{id}.deb"))).unwrap();
        let mut files = 0;
        let mut paths = crate::vendor::lookup(id).unwrap().payload();
        visit(&deb, |name, file, reader| {
            assert!(name.starts_with("usr/") || name == "usr");
            assert_ne!(name, "usr/bin/slack");
            let mut size = file.size as usize;
            while size > 0 {
                let slice = reader.take(size)?;
                if slice.is_empty() {
                    return None;
                }
                size -= slice.len();
            }
            paths.retain(|p| p != name);
            files += 1;
            Some(())
        })
        .unwrap();
        assert!(paths.is_empty() && files > minimum);
        assert!(visit(&deb[..deb.len() / 2], |_, _, _| Some(())).is_none());
    }
}
