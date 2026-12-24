//! Pinned toolchains for LXE, from the official archives of their makers. The
//! Rust version is the nightly which scripts/build.sh builds anyOS with. To
//! change a version, take size and digest from the same dist folder and run
//! the ignored test below with the downloaded files.
use alloc::{format, string::String};
use libzip::{tar::TarEntry, xz::XzStream};

/// Records which version is complete.
pub(crate) const STAMP: &str = "lxe-toolchain";
const DICTIONARY: usize = 128 * 1024 * 1024;

pub(crate) struct Toolchain {
    /// The word for it on the command line.
    pub name: &'static str,
    pub title: &'static str,
    pub version: &'static str,
    /// Place in the Linux system, shared by all users.
    pub folder: &'static str,
    /// Address of the folder with the archives.
    source: &'static str,
    pub archives: &'static [Archive],
    /// Programs which must be there afterwards.
    pub programs: &'static [&'static str],
    /// Only these files are installed. Empty means all but manuals.
    only: &'static [&'static str],
}

pub(crate) const RUST: Toolchain = Toolchain {
    name: "rust",
    title: "Rust",
    version: "2026-06-11",
    folder: "/opt/rust",
    source: "https://static.rust-lang.org/dist/2026-06-11",
    archives: RUST_ARCHIVES,
    programs: &["rustc", "cargo", "rust-analyzer", "rustfmt", "cargo-clippy"],
    only: &[],
};

/// Runs the extensions of anyOS Studio. The one of Debian is too old for many.
pub(crate) const NODE: Toolchain = Toolchain {
    name: "node",
    title: "Node.js",
    version: "24.24.0",
    folder: "/opt/node",
    source: "https://nodejs.org/dist/v24.24.0",
    archives: &[Archive {
        name: "node-v24.24.0-linux-x64",
        size: 32331820,
        checksum: "e18f625c59096773a08eabc889e41a9b44a265478ca3ad36441b66f8216dde17",
        installed: 127112569,
    }],
    programs: &["node"],
    only: &["bin/node", "LICENSE"],
};

/// Shows which lines of Rust programs their tests reach. The programs load the
/// LLVM library of `RUST`, so both have the same version.
pub(crate) const COVERAGE: Toolchain = Toolchain {
    name: "coverage",
    title: "Rust test coverage",
    version: RUST.version,
    folder: "/opt/rust-coverage",
    source: RUST.source,
    archives: &[Archive {
        name: "llvm-tools-nightly-x86_64-unknown-linux-gnu",
        size: 39219484,
        checksum: "5eacc7b9478c5eb562eff9729663c0546e59ecfec6b37a7489eaa0dc230e9359",
        installed: 639720 + 666984,
    }],
    programs: &["llvm-cov", "llvm-profdata"],
    only: &[
        "llvm-tools-preview/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-cov",
        "llvm-tools-preview/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-profdata",
    ],
};

pub(crate) const ALL: &[&Toolchain] = &[&RUST, &NODE, &COVERAGE];

pub(crate) struct Archive {
    pub name: &'static str,
    pub size: u32,
    checksum: &'static str,
    /// Bytes of the files that are installed.
    pub installed: u64,
}

const RUST_ARCHIVES: &[Archive] = &[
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

impl Archive {
    pub fn verify(&self, bytes: u64, hash: &[u8; 32]) -> bool {
        let mut hex = String::with_capacity(64);
        for b in hash {
            hex.push_str(&format!("{b:02x}"));
        }
        bytes == self.size as u64 && hex == self.checksum
    }
}

impl Toolchain {
    pub fn url(&self, archive: &Archive) -> String {
        format!("{}/{}.tar.xz", self.source, archive.name)
    }

    pub fn download_size(&self) -> u64 {
        self.archives.iter().map(|a| a.size as u64).sum()
    }

    pub fn installed_size(&self) -> u64 {
        self.archives.iter().map(|a| a.installed).sum()
    }

    /// "<archive>/<component>/lib/x" becomes "lib/x", or "<archive>/bin/x"
    /// becomes "bin/x" where only some files are wanted. Everything that is
    /// not installed gives None in the inner option. The outer one is None for
    /// names which could leave the target folder.
    fn target<'a>(&self, name: &'a str) -> Option<Option<&'a str>> {
        let name = name.trim_end_matches('/');
        if name.starts_with('/')
            || name.contains(['\\', '\0', '\n', '\r'])
            || name.split('/').any(|part| matches!(part, "" | "." | ".."))
        {
            return None;
        }
        if !self.only.is_empty() {
            let rel = name.split_once('/').map_or("", |parts| parts.1);
            // Programs go to "bin", wherever the archive has them.
            let at = rel.rfind("/bin/").map_or(0, |n| n + 1);
            return Some(self.only.contains(&rel).then(|| &rel[at..]));
        }
        let rel = name.splitn(3, '/').nth(2).unwrap_or("");
        let skip = matches!(rel, "" | "manifest.in")
            || ["share/doc", "share/man"].iter().any(|dir| {
                rel.strip_prefix(dir)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            });
        Some((!skip).then_some(rel))
    }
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
/// files, above all links, makes the archive invalid. Only where few files are
/// wanted, links with other names are passed over.
pub(crate) fn visit(
    toolchain: &Toolchain,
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
                match toolchain.target(&name)? {
                    Some(rel) => entry(rel, &file, &mut input)?,
                    None => skip(&mut input, size)?,
                }
            }
            b'2' if size == 0 && !toolchain.only.is_empty() => {
                let name = long_name.take().unwrap_or_else(|| file.name.clone());
                if toolchain.target(&name)?.is_some() {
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
    fn paths_stay_in_the_folder() {
        let target = |name| RUST.target(name);
        assert_eq!(NODE.target("node/bin/node"), Some(Some("bin/node")));
        assert_eq!(NODE.target("node/bin/npm"), Some(None));
        assert_eq!(NODE.target("node/../bin/node"), None);
        assert_eq!(NODE.target("node/LICENSE"), Some(Some("LICENSE")));
        let tool = "a/llvm-tools-preview/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-cov";
        assert_eq!(COVERAGE.target(tool), Some(Some("bin/llvm-cov")));
        assert_eq!(COVERAGE.target(&format!("{tool}x")), Some(None));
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
    #[ignore = "requires the archives of TOOLCHAIN in ARCHIVES"]
    fn pinned_archives() {
        use libtls::crypto::sha256::sha256;
        let dir = std::path::PathBuf::from(std::env::var_os("ARCHIVES").unwrap());
        let name = std::env::var("TOOLCHAIN").unwrap();
        let toolchain = ALL.iter().find(|t| t.name == name).unwrap();
        let mut programs = toolchain.programs.to_vec();
        for archive in toolchain.archives {
            let data = std::fs::read(dir.join(format!("{}.tar.xz", archive.name))).unwrap();
            assert!(archive.verify(data.len() as u64, &sha256(&data)), "{}", archive.name);
            let mut size = 0;
            visit(toolchain, &data, |rel, file, input| {
                programs.retain(|p| rel != format!("bin/{p}") || file.mode & 0o111 == 0);
                assert!(rel.len() < 170, "{rel}");
                size += file.size;
                skip(input, file.size as usize)
            })
            .unwrap();
            assert_eq!(size, archive.installed, "{}", archive.name);
            let half = &data[..data.len() / 2];
            assert!(visit(toolchain, half, |_, f, i| skip(i, f.size as usize)).is_none());
        }
        assert!(programs.is_empty(), "{programs:?}");
    }
}
