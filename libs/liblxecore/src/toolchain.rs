//! Pinned toolchains for LXE, from the official archives of their makers. The
//! Rust version is the nightly which scripts/build.sh builds anyOS with. To
//! change a version, take size and digest from the same dist folder and run
//! the ignored test below with the downloaded files.
use alloc::{format, string::String};

/// Records which version is complete.
pub(crate) const STAMP: &str = "lxe-toolchain";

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
    /// Programs which must be there afterwards, below the folder.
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
    programs: &["bin/rustc", "bin/cargo", "bin/rust-analyzer", "bin/rustfmt", "bin/cargo-clippy"],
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
        ..USUAL
    }],
    programs: &["bin/node"],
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
        ..USUAL
    }],
    programs: &["bin/llvm-cov", "bin/llvm-profdata"],
    only: &[
        "llvm-tools-preview/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-cov",
        "llvm-tools-preview/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-profdata",
    ],
};

/// Builds, runs and debugs C# programs. The .NET SDK and the language server are
/// from Microsoft, the debugger is from Samsung. All of them are free software
/// under the MIT license.
pub(crate) const DOTNET: Toolchain = Toolchain {
    name: "dotnet",
    title: ".NET",
    version: "10.0.405",
    folder: "/opt/dotnet",
    source: "https://builds.dotnet.microsoft.com/dotnet/Sdk/10.0.405",
    archives: &[
        Archive {
            name: "dotnet-sdk-10.0.405-linux-x64",
            size: 243163691,
            checksum: "503f51433c556f1e9c7dacfd2f30d0c77fa4a4d0d9fb0d80859255a15f7fd56f",
            installed: 645035759,
            packing: Packing::Gzip,
            place: Some(("./", "")),
            ..USUAL
        },
        Archive {
            name: "roslyn-language-server.linux-x64.5.13.0-1.26514.10",
            size: 66639284,
            checksum: "f8f880a763af02082ea07bd70923eace61bc2c5d03ed762fa5b2db95877ccf14",
            installed: 154273660,
            packing: Packing::Nupkg,
            source: "https://api.nuget.org/v3-flatcontainer/roslyn-language-server.linux-x64/5.13.0-1.26514.10",
            place: Some(("tools/net10.0/linux-x64/", "roslyn/")),
        },
        // Later ones are made for a newer C library than this Linux has.
        Archive {
            name: "netcoredbg-linux-amd64",
            size: 3496193,
            checksum: "3814341c028c81ff7eea03ac316ad92e9ad7d705d2a00e3e3df269cdc241c763",
            installed: 9427784,
            packing: Packing::Gzip,
            source: "https://github.com/Samsung/netcoredbg/releases/download/3.1.3-1062",
            place: Some(("netcoredbg/", "debugger/")),
        },
    ],
    programs: &["dotnet", "roslyn/Microsoft.CodeAnalysis.LanguageServer.dll", "debugger/netcoredbg"],
    only: &[],
};

pub(crate) const ALL: &[&Toolchain] = &[&RUST, &NODE, &COVERAGE, &DOTNET];

pub(crate) struct Archive {
    pub name: &'static str,
    pub size: u32,
    checksum: &'static str,
    /// Bytes of the files that are installed.
    pub installed: u64,
    pub packing: Packing,
    /// Only for an archive that is not in the `source` of its toolchain.
    source: &'static str,
    /// What replaces the start of the names. Without one the names are read as
    /// `Toolchain::target` describes.
    place: Option<(&'static str, &'static str)>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Packing {
    Xz,
    Gzip,
    /// A package of the .NET world, which is a zip archive.
    Nupkg,
}

impl Packing {
    pub fn ending(self) -> &'static str {
        match self {
            Self::Xz => "tar.xz",
            Self::Gzip => "tar.gz",
            Self::Nupkg => "nupkg",
        }
    }
}

/// The usual kind of archive, for what an entry leaves out.
const USUAL: Archive =
    Archive { name: "", size: 0, checksum: "", installed: 0, packing: Packing::Xz, source: "", place: None };

const RUST_ARCHIVES: &[Archive] = &[
    Archive {
        name: "rustc-nightly-x86_64-unknown-linux-gnu",
        size: 81002776,
        checksum: "c7105f2489d266761d4b8f6e66da9ffb390feaf563b2515ff80327d84a2ef0f0",
        installed: 392862888,
        ..USUAL
    },
    Archive {
        name: "rust-std-nightly-x86_64-unknown-linux-gnu",
        size: 30446932,
        checksum: "84ecdfc98802bbe18ab14c92e87591a6b882ed365c356a04a11c6aa2888b4626",
        installed: 171255825,
        ..USUAL
    },
    Archive {
        name: "cargo-nightly-x86_64-unknown-linux-gnu",
        size: 11165728,
        checksum: "34d3f66fa895b249dcfcdf8e4a9aa15a923f3c1b5e1b0ea7e8ee70701aec5e4b",
        installed: 42940764,
        ..USUAL
    },
    Archive {
        name: "rust-src-nightly",
        size: 5681160,
        checksum: "7587fb99632980d6703f0f8ddc457f0931b62ce5d35d71377118fef47a086caf",
        installed: 71464352,
        ..USUAL
    },
    Archive {
        name: "rust-analyzer-nightly-x86_64-unknown-linux-gnu",
        size: 9634620,
        checksum: "e7f2137b4c76659e79b9372c8076174c1fbd4423035bdd53f7e7c9c536175b45",
        installed: 45245904,
        ..USUAL
    },
    Archive {
        name: "clippy-nightly-x86_64-unknown-linux-gnu",
        size: 4942496,
        checksum: "70deb3f26141dd5f363f48db22402229b57404b5095e38d21608367b648665f4",
        installed: 23761680,
        ..USUAL
    },
    Archive {
        name: "rustfmt-nightly-x86_64-unknown-linux-gnu",
        size: 2157224,
        checksum: "5178338e80644096b316bd73b698f823a11dac78e246ec6d324299f1668b20a2",
        installed: 8999704,
        ..USUAL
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
        let source = if archive.source.is_empty() { self.source } else { archive.source };
        format!("{source}/{}.{}", archive.name, archive.packing.ending())
    }

    /// Whether links may stand beside the few files that are wanted.
    pub fn passes_links(&self) -> bool {
        !self.only.is_empty()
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
        let name = safe(name)?;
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

/// The name without the slash of folders, if it stays in the target folder.
fn safe(name: &str) -> Option<&str> {
    let name = name.trim_end_matches('/');
    let bad = name.starts_with('/')
        || name.contains(['\\', '\0', '\n', '\r'])
        || name.split('/').any(|part| matches!(part, "" | "." | ".."));
    (!bad).then_some(name)
}

impl Archive {
    /// The place of a file below the folder of its toolchain. The options are
    /// those of `Toolchain::target`.
    pub fn target(&self, toolchain: &Toolchain, name: &str) -> Option<Option<String>> {
        let Some((from, to)) = self.place else {
            return Some(toolchain.target(name)?.map(String::from));
        };
        match name.strip_prefix(from) {
            Some("") => Some(None),
            Some(rest) => Some(Some(format!("{to}{}", safe(rest)?))),
            None => safe(name).map(|_| None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "host")]
    use crate::toolchain_archive::visit;

    #[test]
    fn archives_have_their_place() {
        let [sdk, server, debugger] = DOTNET.archives else { panic!() };
        let target = |archive: &Archive, name| archive.target(&DOTNET, name);
        assert_eq!(target(sdk, "./"), Some(None));
        assert_eq!(target(sdk, "./sdk/"), Some(Some("sdk".into())));
        assert_eq!(target(sdk, "./dotnet"), Some(Some("dotnet".into())));
        assert_eq!(target(sdk, "./../x"), None);
        assert_eq!(target(server, "tools/net10.0/linux-x64/a.dll"), Some(Some("roslyn/a.dll".into())));
        assert_eq!(target(server, "ThirdPartyNotices.rtf"), Some(None));
        assert_eq!(target(server, "../a.dll"), None);
        assert_eq!(target(debugger, "netcoredbg/netcoredbg"), Some(Some("debugger/netcoredbg".into())));
        assert!(DOTNET.url(debugger).ends_with("/3.1.3-1062/netcoredbg-linux-amd64.tar.gz"));
        assert!(DOTNET.url(server).ends_with("-1.26514.10.nupkg"));
    }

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
            let data = std::fs::read(dir.join(format!("{}.{}", archive.name, archive.packing.ending()))).unwrap();
            assert!(archive.verify(data.len() as u64, &sha256(&data)), "{}", archive.name);
            let mut size = 0;
            let half = data[..data.len() / 2].to_vec();
            visit(toolchain, archive, data, |rel, file, input| {
                programs.retain(|p| rel != *p || !p.ends_with(".dll") && file.mode & 0o111 == 0);
                assert!(rel.len() < 170, "{rel}");
                size += file.size;
                input.skip(file.size)
            })
            .unwrap();
            assert_eq!(size, archive.installed, "{}", archive.name);
            assert!(visit(toolchain, archive, half, |_, file, input| input.skip(file.size)).is_none());
        }
        assert!(programs.is_empty(), "{programs:?}");
    }
}
