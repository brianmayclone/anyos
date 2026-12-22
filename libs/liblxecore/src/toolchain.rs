//! Pinned Rust toolchain for LXE. The archives are the official ones of the
//! nightly which scripts/build.sh builds anyOS with. To change the version,
//! take size and digest from the same dist folder and run the ignored test
//! below with the downloaded files.
use alloc::{format, string::String};
use libzip::{tar::TarEntry, xz::XzStream};

pub(crate) const DATE: &str = "2026-06-11";
/// Place in the Linux system, shared by all users.
pub(crate) const FOLDER: &str = "/opt/rust";
/// Records which version is complete.
pub(crate) const STAMP: &str = "lxe-toolchain";
const DICTIONARY: usize = 128 * 1024 * 1024;

pub(crate) struct Archive {
    pub name: &'static str,
    pub size: u32,
    checksum: &'static str,
    /// Bytes of the files that are installed.
    pub installed: u64,
}

pub(crate) const ARCHIVES: &[Archive] = &[
    Archive {
        name: "rustc-nightly-x86_64-unknown-linux-gnu",
        size: 81002776,
        checksum: "c7105f2489d266761d4b8f6e66da9ffb390feaf563b2515ff80327d84a2ef0f0",
        installed: 392862888,
    },
    Archive {
        name: "rust-std-nightly-x86_64-unknown-linux-gnu",
        size: 30446932,
        checksum: "84ecdfc98802bbe18ab14c92e87591a6b882ed365c356a04a11c6aa2888b4626",
        installed: 171255825,
    },
    Archive {
        name: "cargo-nightly-x86_64-unknown-linux-gnu",
        size: 11165728,
        checksum: "34d3f66fa895b249dcfcdf8e4a9aa15a923f3c1b5e1b0ea7e8ee70701aec5e4b",
        installed: 42940764,
    },
    Archive {
        name: "rust-src-nightly",
        size: 5681160,
        checksum: "7587fb99632980d6703f0f8ddc457f0931b62ce5d35d71377118fef47a086caf",
        installed: 71464352,
    },
    Archive {
        name: "rust-analyzer-nightly-x86_64-unknown-linux-gnu",
        size: 9634620,
        checksum: "e7f2137b4c76659e79b9372c8076174c1fbd4423035bdd53f7e7c9c536175b45",
        installed: 45245904,
    },
    Archive {
        name: "clippy-nightly-x86_64-unknown-linux-gnu",
        size: 4942496,
        checksum: "70deb3f26141dd5f363f48db22402229b57404b5095e38d21608367b648665f4",
        installed: 23761680,
    },
    Archive {
        name: "rustfmt-nightly-x86_64-unknown-linux-gnu",
        size: 2157224,
        checksum: "5178338e80644096b316bd73b698f823a11dac78e246ec6d324299f1668b20a2",
        installed: 8999704,
    },
];

/// Programs which must be there afterwards.
pub(crate) const PROGRAMS: &[&str] =
    &["rustc", "cargo", "rust-analyzer", "rustfmt", "cargo-clippy"];

impl Archive {
    pub fn url(&self) -> String {
        format!("https://static.rust-lang.org/dist/{DATE}/{}.tar.xz", self.name)
    }

    pub fn verify(&self, bytes: u64, hash: &[u8; 32]) -> bool {
        let mut hex = String::with_capacity(64);
        for b in hash {
            hex.push_str(&format!("{b:02x}"));
        }
        bytes == self.size as u64 && hex == self.checksum
    }
}

pub(crate) fn download_size() -> u64 {
    ARCHIVES.iter().map(|a| a.size as u64).sum()
}

pub(crate) fn installed_size() -> u64 {
    ARCHIVES.iter().map(|a| a.installed).sum()
}

/// "<archive>/<component>/lib/x" becomes "lib/x". Files about the archive
/// itself and manuals give None in the inner option. The outer one is None for
/// names which could leave the target folder.
fn target(name: &str) -> Option<Option<&str>> {
    let name = name.trim_end_matches('/');
    if name.starts_with('/')
        || name.contains(['\\', '\0', '\n', '\r'])
        || name.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        return None;
    }
    let mut parts = name.splitn(3, '/');
    let rel = parts.nth(2).unwrap_or("");
    let skip = matches!(rel, "" | "manifest.in")
        || ["share/doc", "share/man"].iter().any(|dir| {
            rel.strip_prefix(dir)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        });
    Some((!skip).then_some(rel))
}

fn skip(input: &mut XzStream<'_>, mut size: usize) -> Option<()> {
    while size > 0 {
        let part = input.take(size)?;
        if part.is_empty() {
            return None;
        }
        size -= part.len();
    }
    Some(())
}

/// Calls `entry` for every folder and file to install. It has to consume
/// exactly the size of the file. Anything else than folders and regular
/// files, above all links, makes the archive invalid.
pub(crate) fn visit(
    archive: &[u8],
    mut entry: impl FnMut(&str, &TarEntry, &mut XzStream<'_>) -> Option<()>,
) -> Option<()> {
    let mut input = XzStream::new(archive, DICTIONARY)?;
    let mut long_name = None::<String>;
    let mut header = [0; 512];
    loop {
        input.read_exact(&mut header)?;
        if header.iter().all(|&b| b == 0) {
            // Reading to the end checks the index of the container.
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
            b'0' | 0 | b'5' if file.typeflag != b'5' || size == 0 => {
                let name = long_name.take().unwrap_or_else(|| file.name.clone());
                match target(&name)? {
                    Some(rel) => entry(rel, &file, &mut input)?,
                    None => skip(&mut input, size)?,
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
    fn paths_stay_in_the_folder() {
        assert_eq!(target("a/rustc/bin/rustc"), Some(Some("bin/rustc")));
        assert_eq!(target("a/rustc/lib/"), Some(Some("lib")));
        for ignored in [
            "a",
            "a/version",
            "a/rustc",
            "a/rustc/manifest.in",
            "a/rustc/share/doc/rust/x",
            "a/rustc/share/man",
        ] {
            assert_eq!(target(ignored), Some(None), "{ignored}");
        }
        assert_eq!(target("a/rustc/share/docs"), Some(Some("share/docs")));
        for bad in ["/a/b/c", "a/b/../c", "a/b/c/..", "a//b/c", "a/b/./c", "a/b/c\\d", ""] {
            assert_eq!(target(bad), None, "{bad}");
        }
    }

    #[cfg(feature = "host")]
    #[test]
    #[ignore = "requires the archives in RUST_ARCHIVES"]
    fn pinned_archives() {
        use libtls::crypto::sha256::sha256;
        let dir = std::path::PathBuf::from(std::env::var_os("RUST_ARCHIVES").unwrap());
        let mut programs: alloc::vec::Vec<_> = PROGRAMS.to_vec();
        for archive in ARCHIVES {
            let data = std::fs::read(dir.join(format!("{}.tar.xz", archive.name))).unwrap();
            assert!(archive.verify(data.len() as u64, &sha256(&data)), "{}", archive.name);
            let mut size = 0;
            visit(&data, |rel, file, input| {
                programs.retain(|p| rel != format!("bin/{p}") || file.mode & 0o111 == 0);
                assert!(rel.len() < 170, "{rel}");
                size += file.size;
                skip(input, file.size as usize)
            })
            .unwrap();
            assert_eq!(size, archive.installed, "{}", archive.name);
            let half = &data[..data.len() / 2];
            assert!(visit(half, |_, f, i| skip(i, f.size as usize)).is_none());
        }
        assert!(programs.is_empty(), "{programs:?}");
    }
}
