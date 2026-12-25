//! Reads the archives of toolchains file by file.
use crate::toolchain::{Archive, Packing, Toolchain};
use alloc::{string::String, vec::Vec};
use libzip::{gzip::GzipReader, tar::TarEntry, xz::XzStream, zip::ZipReader};

const DICTIONARY: usize = 128 * 1024 * 1024;

/// A folder or file to install.
pub(crate) struct Item {
    pub folder: bool,
    pub size: u64,
    pub mode: u32,
}

/// The content of an archive, unpacked as it is read.
pub(crate) enum Input<'a> {
    Xz(XzStream<'a>),
    Gzip(GzipReader<'a>),
    /// One file of a package. Second, what is read already.
    File(Vec<u8>, usize),
}

impl Input<'_> {
    /// At most `len` bytes, none at the end.
    pub fn take(&mut self, len: usize) -> Option<&[u8]> {
        match self {
            Self::Xz(input) => input.take(len),
            Self::Gzip(input) => input.take(len),
            Self::File(data, at) => {
                let start = *at;
                *at = data.len().min(start + len);
                Some(&data[start..*at])
            }
        }
    }

    fn read_exact(&mut self, mut block: &mut [u8]) -> Option<()> {
        while !block.is_empty() {
            let part = self.take(block.len())?;
            if part.is_empty() {
                return None;
            }
            block[..part.len()].copy_from_slice(part);
            block = &mut block[part.len()..];
        }
        Some(())
    }

    pub fn skip(&mut self, mut size: u64) -> Option<()> {
        while size > 0 {
            let part = self.take(size.min(1 << 20) as usize)?.len();
            if part == 0 {
                return None;
            }
            size -= part as u64;
        }
        Some(())
    }
}

/// Calls `entry` for every folder and file to install. It has to consume
/// exactly the size of the file. Anything else than folders and regular
/// files, above all links, makes the archive invalid. Links that would not be
/// installed anyway are passed over.
pub(crate) fn visit(
    toolchain: &Toolchain,
    archive: &Archive,
    data: Vec<u8>,
    mut entry: impl FnMut(&str, &Item, &mut Input<'_>) -> Option<()>,
) -> Option<()> {
    let input = match archive.packing {
        Packing::Xz => Input::Xz(XzStream::new(&data, DICTIONARY)?),
        Packing::Gzip | Packing::Npm => Input::Gzip(GzipReader::new(&data)?),
        Packing::Nupkg | Packing::Zip => return visit_package(toolchain, archive, data, entry),
        Packing::Jar => {
            let item = Item { folder: false, size: data.len() as u64, mode: 0o644 };
            return entry(archive.place?.1, &item, &mut Input::File(data, 0));
        }
    };
    visit_tar(toolchain, archive, input, &mut entry)
}

fn visit_package(
    toolchain: &Toolchain,
    archive: &Archive,
    data: Vec<u8>,
    mut entry: impl FnMut(&str, &Item, &mut Input<'_>) -> Option<()>,
) -> Option<()> {
    let package = ZipReader::parse(data)?;
    for (index, file) in package.entries.iter().enumerate() {
        let Some(rel) = archive.target(toolchain, &file.name)? else { continue };
        let size = u64::from(file.uncompressed_size);
        let folder = file.name.ends_with('/');
        let content = if folder { Vec::new() } else { package.extract(index)? };
        if content.len() as u64 != size {
            return None;
        }
        // Nothing is read about rights, so programs have to be known.
        let mode = if toolchain.programs.contains(&rel.as_str()) { 0o755 } else { 0o644 };
        entry(&rel, &Item { folder, size, mode }, &mut Input::File(content, 0))?;
    }
    Some(())
}

/// The path in records like "14 path=a/b.c\n". None if they change anything
/// else that matters here.
fn path_of(mut records: &[u8]) -> Option<Option<String>> {
    let mut path = None;
    while !records.is_empty() {
        let digits = records.iter().position(|&b| b == b' ').filter(|n| (1..=5).contains(n))?;
        let length: usize = core::str::from_utf8(&records[..digits]).ok()?.parse().ok()?;
        let record = records.get(digits + 1..length)?.strip_suffix(b"\n")?;
        let split = record.iter().position(|&b| b == b'=')?;
        match &record[..split] {
            b"path" => path = Some(String::from_utf8(record[split + 1..].to_vec()).ok()?),
            b"size" | b"linkpath" => return None,
            _ => {}
        }
        records = &records[length..];
    }
    Some(path)
}

fn visit_tar(
    toolchain: &Toolchain,
    archive: &Archive,
    mut input: Input<'_>,
    entry: &mut dyn FnMut(&str, &Item, &mut Input<'_>) -> Option<()>,
) -> Option<()> {
    let mut long_name = None::<String>;
    let mut header = [0; 512];
    loop {
        input.read_exact(&mut header)?;
        if header.iter().all(|&b| b == 0) {
            // Reading to the end checks what the container says about it.
            loop {
                let rest = input.take(65536)?;
                if rest.is_empty() {
                    return long_name.is_none().then_some(());
                }
                if rest.iter().any(|&b| b != 0) {
                    return None;
                }
            }
        }
        let file = TarEntry::from_header(&header, 0)?;
        let size = usize::try_from(file.size).ok()?;
        match file.typeflag {
            b'L' if long_name.is_none() && (1..=4096).contains(&size) => {
                let mut name = alloc::vec![0; size];
                input.read_exact(&mut name)?;
                while name.last() == Some(&0) {
                    name.pop();
                }
                long_name = Some(String::from_utf8(name).ok()?);
            }
            // More about the next file.
            b'x' if long_name.is_none() && (1..=65536).contains(&size) => {
                let mut records = alloc::vec![0; size];
                input.read_exact(&mut records)?;
                long_name = path_of(&records)?;
            }
            b'0' | 0 | b'5' if file.typeflag != b'5' || size == 0 => {
                let name = long_name.take().unwrap_or(file.name);
                let item = Item { folder: file.typeflag == b'5', size: file.size, mode: file.mode };
                match archive.target(toolchain, &name)? {
                    Some(rel) => entry(&rel, &item, &mut input)?,
                    None => input.skip(file.size)?,
                }
            }
            b'2' if size == 0 => {
                let name = long_name.take().unwrap_or(file.name);
                if archive.target(toolchain, &name)?.is_some() {
                    return None;
                }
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
    fn names_in_records() {
        assert_eq!(path_of("13 path=a/\u{de}\n".as_bytes()), Some(Some("a/\u{de}".into())));
        assert_eq!(path_of(b"11 mtime=1\n12 path=a/b\n"), Some(Some("a/b".into())));
        assert_eq!(path_of(b"11 mtime=1\n"), Some(None));
        for bad in [&b"9 size=1\n"[..], b"99 path=a\n", b"3 path=a\n", b"path=a\n", b"0 path=a\n", b"10 path=ab"] {
            assert_eq!(path_of(bad), None, "{bad:?}");
        }
    }
}
