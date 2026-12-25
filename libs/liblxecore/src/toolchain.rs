//! Pinned toolchains for LXE, from the official archives of their makers. The
//! Rust version is the nightly which scripts/build.sh builds anyOS with. To
//! change a version, take size and digest from the same dist folder and run
//! the ignored test below with the downloaded files.
use alloc::{format, string::String};

/// Below the folder of a toolchain while it builds something.
pub(crate) const WORK: &str = "work";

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
    /// Only these files are installed, and folders with a slash at the end.
    /// Empty means all but manuals.
    only: &'static [&'static str],
    /// Programs in "bin" that are only links in the archive: their name and
    /// the script for the interpreter, below the folder. No link is unpacked.
    pub scripts: &'static [(&'static str, &'static str)],
    /// Files of the archive that nobody needs.
    skips: fn(&str) -> bool,
    /// Programs of which there are only sources. The toolchain builds them.
    pub builds: &'static [Build],
    /// Address of the terms that the user has to accept first. Empty for free
    /// software.
    pub terms: &'static str,
}

/// A program in Go. The toolchain compares the sources with the public list
/// of checksums before it builds them.
pub(crate) struct Build {
    /// With its version.
    pub package: &'static str,
    /// Bytes of the program, about.
    pub installed: u64,
    /// Bytes that the sources and what is built from them take meanwhile.
    pub room: u64,
}

const NOTHING: fn(&str) -> bool = |_| false;

pub(crate) const RUST: Toolchain = Toolchain {
    name: "rust",
    title: "Rust",
    version: "2026-06-11",
    folder: "/opt/rust",
    source: "https://static.rust-lang.org/dist/2026-06-11",
    archives: RUST_ARCHIVES,
    programs: &["bin/rustc", "bin/cargo", "bin/rust-analyzer", "bin/rustfmt", "bin/cargo-clippy"],
    only: &[],
    scripts: &[],
    skips: NOTHING,
    builds: &[],
    terms: "",
};

/// Runs the extensions of anyOS Studio and projects in JavaScript. The one of
/// Debian is too old for many. It comes with npm.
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
        installed: 127112569 + 12287153,
        ..USUAL
    }],
    programs: &["bin/node", "lib/node_modules/npm/bin/npm-cli.js"],
    only: &["bin/node", "LICENSE", "lib/node_modules/npm/"],
    scripts: &[("npm", "lib/node_modules/npm/bin/npm-cli.js"), ("npx", "lib/node_modules/npm/bin/npx-cli.js")],
    skips: NOTHING,
    builds: &[],
    terms: "",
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
    scripts: &[],
    skips: NOTHING,
    builds: &[],
    terms: "",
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
    scripts: &[],
    skips: NOTHING,
    builds: &[],
    terms: "",
};

/// Code assistance for websites: TypeScript as one program, which reads
/// JavaScript too, and the libraries for HTML and CSS. TypeScript is under the
/// Apache license, the others are under the MIT license.
pub(crate) const WEB: Toolchain = Toolchain {
    name: "web",
    title: "Web assistance",
    version: "7.1.2",
    folder: "/opt/web",
    source: "https://registry.npmjs.org",
    archives: &[
        Archive {
            name: "typescript-linux-x64-7.1.2",
            size: 11185715,
            checksum: "aebf2043dea481bfe914e5c5243c3cd988ab3b390a412340de0f96583938e866",
            installed: 30682668,
            packing: Packing::Npm,
            source: "https://registry.npmjs.org/@typescript/typescript-linux-x64/-",
            place: Some(("package/", "typescript/")),
        },
        Archive {
            name: "vscode-html-languageservice-5.6.2",
            size: 279402,
            checksum: "a519e4029da8cf4d7d4cf6d882307038635f203c505862a4ef68f18fa194322a",
            installed: 2003649,
            packing: Packing::Npm,
            source: "https://registry.npmjs.org/vscode-html-languageservice/-",
            place: Some(("package/", "node_modules/vscode-html-languageservice/")),
        },
        Archive {
            name: "vscode-css-languageservice-6.3.10",
            size: 451792,
            checksum: "75dfff4a7b2a9b8df08c17d5444a8224a3701e29fc30c2539db12a7a9ffc9448",
            installed: 4674871,
            packing: Packing::Npm,
            source: "https://registry.npmjs.org/vscode-css-languageservice/-",
            place: Some(("package/", "node_modules/vscode-css-languageservice/")),
        },
        Archive {
            name: "vscode-languageserver-types-3.18.6",
            size: 79488,
            checksum: "6060109abc144d5179a4fbac98344d53e4cf10e928d6059f703f6f3ae0f62ed8",
            installed: 414920,
            packing: Packing::Npm,
            source: "https://registry.npmjs.org/vscode-languageserver-types/-",
            place: Some(("package/", "node_modules/vscode-languageserver-types/")),
        },
        Archive {
            name: "vscode-languageserver-textdocument-1.0.16",
            size: 8576,
            checksum: "3d00e3f62041ffb10b220a14b057116a9812ee41e04cc7eef12a78ca46302599",
            installed: 46534,
            packing: Packing::Npm,
            source: "https://registry.npmjs.org/vscode-languageserver-textdocument/-",
            place: Some(("package/", "node_modules/vscode-languageserver-textdocument/")),
        },
        Archive {
            name: "vscode-uri-3.2.0",
            size: 59281,
            checksum: "12fa4a47728ca404c3a679e351eda6c54030c8ed3dd9bc6762ab0be1bf04014b",
            installed: 204769,
            packing: Packing::Npm,
            source: "https://registry.npmjs.org/vscode-uri/-",
            place: Some(("package/", "node_modules/vscode-uri/")),
        },
        Archive {
            name: "l10n-0.0.18",
            size: 4548,
            checksum: "f1c2dc897488595f6bb42121869f525c6c6a5f7c8dca550754199c3251ed7c5c",
            installed: 16419,
            packing: Packing::Npm,
            source: "https://registry.npmjs.org/@vscode/l10n/-",
            place: Some(("package/", "node_modules/@vscode/l10n/")),
        },
    ],
    programs: &[
        "typescript/lib/tsc",
        "node_modules/vscode-html-languageservice/package.json",
        "node_modules/vscode-css-languageservice/package.json",
    ],
    only: &[],
    scripts: &[],
    skips: NOTHING,
    builds: &[],
    terms: "",
};

/// The one of Debian is years old. The debugger is GDB, for which Go brings a
/// script along. The code assistance has the same BSD license as Go.
pub(crate) const GO: Toolchain = Toolchain {
    name: "go",
    title: "Go",
    version: "1.27.5-0.25.0",
    folder: "/opt/go",
    source: "https://go.dev/dl",
    archives: &[Archive {
        name: "go1.27.5.linux-amd64",
        size: 70771336,
        checksum: "174b28eaedab04ef98bf14ee72d24122d14f66fcde618c76028b61d9f88fff91",
        installed: 190489067,
        packing: Packing::Gzip,
        place: Some(("go/", "")),
        ..USUAL
    }],
    programs: &["bin/go", "bin/gofmt", "bin/gopls"],
    only: &[],
    scripts: &[],
    // More than half of the files are tests of Go itself.
    skips: |rel| {
        ["test/", "api/"].iter().any(|folder| rel.starts_with(folder)) || rel.contains("/testdata/") || rel.ends_with("_test.go")
    },
    builds: &[Build { package: "golang.org/x/tools/gopls@v0.25.0", installed: 32141472, room: 640 << 20 }],
    terms: "",
};

/// The language server needs a newer Java than Debian has, so programs get the
/// same. Java is under the GPL with the Classpath Exception, the server and the
/// debugger inside it are under the EPL and Maven is under the Apache license.
pub(crate) const JAVA: Toolchain = Toolchain {
    name: "java",
    title: "Java",
    version: "25.0.5.1-3.9.16-1.64.0",
    folder: "/opt/java",
    source: "https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.0.5.1%2B2",
    archives: &[
        Archive {
            name: "OpenJDK25U-jdk_x64_linux_hotspot_25.0.5.1_2",
            size: 141362230,
            checksum: "760f91b22c3efc9bd1b64ff950598231be82928cc807e30691a0e7a2995a62c0",
            installed: 315908074,
            packing: Packing::Gzip,
            place: Some(("jdk-25.0.5.1+2/", "jdk/")),
            ..USUAL
        },
        Archive {
            name: "apache-maven-3.9.16-bin",
            size: 9278065,
            checksum: "80ffca22aed9e8b9713a232f3394fd81d7f20322df75efdb2b047dbd3e3a23bb",
            installed: 10869833,
            packing: Packing::Gzip,
            source: "https://repo1.maven.org/maven2/org/apache/maven/apache-maven/3.9.16",
            place: Some(("apache-maven-3.9.16/", "maven/")),
        },
        Archive {
            name: "jdt-language-server-1.64.0-202612071418",
            size: 50600952,
            checksum: "3621cbc4649c676873676bfde8bcf07bf3ed08da19e04bd98ab8aff5debdf6fd",
            installed: 54179448,
            packing: Packing::Gzip,
            source: "https://download.eclipse.org/jdtls/milestones/1.64.0",
            place: Some(("", "server/")),
        },
        Archive {
            name: "com.microsoft.java.debug.plugin-0.53.1",
            size: 2960556,
            checksum: "4f4778d452a6a0665536f43ce4e32403a24be6593336b80dc85a322912859e24",
            installed: 2960556,
            packing: Packing::Jar,
            source: "https://repo1.maven.org/maven2/com/microsoft/java/com.microsoft.java.debug.plugin/0.53.1",
            place: Some(("", "server/debug.jar")),
        },
    ],
    programs: &["jdk/bin/java", "jdk/bin/javac", "maven/bin/mvn", "server/debug.jar"],
    only: &[],
    scripts: &[],
    // The licenses of most modules are links to those of the first.
    skips: |rel| {
        ["man/", "config_mac", "config_win", "config_ss_", "config_unix", "config_linux_arm"].iter().any(|start| rel.starts_with(start))
            || rel.starts_with("legal/") && !rel.starts_with("legal/java.base/")
                && ["/LICENSE", "/ADDITIONAL_LICENSE_INFO", "/ASSEMBLY_EXCEPTION", "jdk.localedata/cldr.md"].iter().any(|end| rel.ends_with(end))
    },
    builds: &[],
    terms: "",
};

/// Builds many projects in Java and runs with the Java above. It is under the
/// Apache license.
pub(crate) const GRADLE: Toolchain = Toolchain {
    name: "gradle",
    title: "Gradle",
    version: "9.9.4",
    folder: "/opt/gradle",
    source: "https://services.gradle.org/distributions",
    archives: &[Archive {
        name: "gradle-9.9.4-bin",
        size: 135071037,
        checksum: "b2e9488498a2495d12f499d55c9a16fc48b1961ef051d384e13276e333de9f9b",
        installed: 152112064,
        packing: Packing::Zip,
        place: Some(("gradle-9.9.4/", "")),
        ..USUAL
    }],
    programs: &["bin/gradle"],
    only: &[],
    scripts: &[],
    skips: |rel| rel.ends_with(".bat"),
    builds: &[],
    terms: "",
};

/// What Google offers to build programs for Android. It is not free software:
/// whoever installs it has to agree to its terms, so anyOS never contains it.
pub(crate) const ANDROID: Toolchain = Toolchain {
    name: "android",
    title: "Android SDK",
    version: "34.3-36.0.0",
    folder: "/opt/android",
    source: "https://dl.google.com/android/repository",
    archives: &[
        Archive {
            name: "platform-34-ext7_r03",
            size: 63180081,
            checksum: "16fdb74c55e59ae3ef52def135aec713508467bd56d7dabcd8c9be31fa8b20f3",
            installed: 99081264,
            packing: Packing::Zip,
            place: Some(("android-34/", "platforms/android-34/")),
            ..USUAL
        },
        Archive {
            name: "build-tools_r36_linux",
            size: 63737259,
            checksum: "5d9ac77fb6ff43d9da518a337b4fcf8f9097113df531d99ccefe80ef7ce8250b",
            installed: 153141817,
            packing: Packing::Zip,
            place: Some(("android-16/", "build-tools/36.0.0/")),
            ..USUAL
        },
    ],
    programs: &[
        "build-tools/36.0.0/aapt",
        "build-tools/36.0.0/aapt2",
        "build-tools/36.0.0/aidl",
        "build-tools/36.0.0/apksigner",
        "build-tools/36.0.0/d8",
        "build-tools/36.0.0/zipalign",
    ],
    only: &[],
    scripts: &[],
    skips: |_| false,
    builds: &[],
    terms: "https://developer.android.com/studio/terms",
};

pub(crate) const ALL: &[&Toolchain] = &[&RUST, &NODE, &COVERAGE, &DOTNET, &WEB, &GO, &JAVA, &GRADLE, &ANDROID];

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
    pub place: Option<(&'static str, &'static str)>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Packing {
    Xz,
    Gzip,
    /// A package of the Node.js world, with another ending.
    Npm,
    /// A package of the .NET world, which is a zip archive.
    Nupkg,
    Zip,
    /// A single file of the Java world, installed as it is.
    Jar,
}

impl Packing {
    pub fn ending(self) -> &'static str {
        match self {
            Self::Xz => "tar.xz",
            Self::Gzip => "tar.gz",
            Self::Npm => "tgz",
            Self::Nupkg => "nupkg",
            Self::Zip => "zip",
            Self::Jar => "jar",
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
    /// A small program that starts a script with the Node.js beside it.
    pub fn starter(&self, script: &str) -> String {
        format!("#!/bin/sh\nexec {0}/bin/node {0}/{script} \"$@\"\n", self.folder)
    }

    pub fn url(&self, archive: &Archive) -> String {
        let source = if archive.source.is_empty() { self.source } else { archive.source };
        format!("{source}/{}.{}", archive.name, archive.packing.ending())
    }

    pub fn download_size(&self) -> u64 {
        self.archives.iter().map(|a| a.size as u64).sum()
    }

    pub fn unpacked_size(&self) -> u64 {
        self.archives.iter().map(|a| a.installed).sum()
    }

    pub fn installed_size(&self) -> u64 {
        self.unpacked_size() + self.builds.iter().map(|b| b.installed).sum::<u64>()
    }

    /// Program and arguments that build one of `builds` for the toolchain in
    /// `folder`. All that is only needed meanwhile goes to `WORK`.
    pub fn build_command(&self, folder: &str, build: &Build) -> String {
        format!(
            "GOENV=off GOTOOLCHAIN=local CGO_ENABLED=0 GOBIN={folder}/bin GOPATH={folder}/{WORK} GOCACHE={folder}/{WORK}/c \
             {folder}/bin/go install -modcacherw -trimpath -ldflags=-s {}",
            build.package
        )
    }

    /// "<archive>/<component>/lib/x" becomes "lib/x", or "<archive>/bin/x"
    /// becomes "bin/x" where only some files are wanted. Everything that is
    /// not installed gives None in the inner option. The outer one is None for
    /// names which could leave the target folder.
    fn target<'a>(&self, name: &'a str) -> Option<Option<&'a str>> {
        let name = safe(name)?;
        if !self.only.is_empty() {
            let rel = name.split_once('/').map_or("", |parts| parts.1);
            if self.only.iter().any(|only| only.ends_with('/') && rel.starts_with(only)) {
                return Some(Some(rel));
            }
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
            Some(rest) => {
                let rel = safe(rest)?;
                // The slash tells a folder.
                Some((!(toolchain.skips)(rest)).then(|| format!("{to}{rel}")))
            }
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
    fn only_android_has_terms() {
        assert!(ALL.iter().all(|t| t.terms.is_empty() == (t.name != "android")));
        let [platform, tools] = ANDROID.archives else { panic!() };
        let target = |archive: &Archive, name| archive.target(&ANDROID, name);
        assert_eq!(target(platform, "android-34/"), Some(None));
        assert_eq!(target(platform, "android-34/android.jar"), Some(Some("platforms/android-34/android.jar".into())));
        assert_eq!(target(tools, "android-16/aapt2"), Some(Some("build-tools/36.0.0/aapt2".into())));
        assert_eq!(target(tools, "android-16/../x"), None);
    }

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
    fn web_packages_get_places_of_their_own() {
        let target = |archive: &Archive, name| archive.target(&WEB, name);
        let [typescript, .., l10n] = WEB.archives else { panic!() };
        assert_eq!(target(typescript, "package/lib/tsc"), Some(Some("typescript/lib/tsc".into())));
        assert_eq!(target(l10n, "package/dist/main.js"), Some(Some("node_modules/@vscode/l10n/dist/main.js".into())));
        assert_eq!(target(l10n, "package/../../x"), None);
        assert_eq!(WEB.url(l10n), "https://registry.npmjs.org/@vscode/l10n/-/l10n-0.0.18.tgz");
    }

    #[test]
    fn go_comes_without_its_tests() {
        let target = |name| GO.archives[0].target(&GO, name);
        assert_eq!(target("go/bin/go"), Some(Some("bin/go".into())));
        assert_eq!(target("go/src/testing/testing.go"), Some(Some("src/testing/testing.go".into())));
        for skipped in ["go/", "go/test/a.go", "go/test/", "go/src/fmt/fmt_test.go", "go/src/go/parser/testdata/x.go"] {
            assert_eq!(target(skipped), Some(None), "{skipped}");
        }
        assert_eq!(target("go/../bin/go"), None);
        assert_eq!(GO.url(&GO.archives[0]), "https://go.dev/dl/go1.27.5.linux-amd64.tar.gz");
        // The kernel takes 256 bytes of arguments.
        assert!(GO.build_command("/opt/go.new", &GO.builds[0]).len() < 252);
    }

    #[test]
    fn java_has_a_folder_for_every_part() {
        let [jdk, maven, server, _] = JAVA.archives else { panic!() };
        let target = |archive: &Archive, name| archive.target(&JAVA, name);
        assert_eq!(target(jdk, "jdk-25.0.5.1+2/bin/java"), Some(Some("jdk/bin/java".into())));
        assert_eq!(target(jdk, "jdk-25.0.5.1+2/legal/java.base/LICENSE"), Some(Some("jdk/legal/java.base/LICENSE".into())));
        assert_eq!(target(jdk, "jdk-25.0.5.1+2/legal/jdk.jlink/LICENSE"), Some(None));
        assert_eq!(target(maven, "apache-maven-3.9.16/bin/mvn"), Some(Some("maven/bin/mvn".into())));
        assert_eq!(target(server, "config_linux/"), Some(Some("server/config_linux".into())));
        assert_eq!(target(server, "config_mac/config.ini"), Some(None));
        assert_eq!(target(server, "../x"), None);
        assert!(JAVA.url(jdk).ends_with("/jdk-25.0.5.1%2B2/OpenJDK25U-jdk_x64_linux_hotspot_25.0.5.1_2.tar.gz"));
        assert!(JAVA.url(&JAVA.archives[3]).ends_with("/0.53.1/com.microsoft.java.debug.plugin-0.53.1.jar"));
    }

    #[test]
    fn gradle_is_a_zip_archive() {
        let target = |name| GRADLE.archives[0].target(&GRADLE, name);
        assert_eq!(target("gradle-9.9.4/bin/gradle"), Some(Some("bin/gradle".into())));
        assert_eq!(target("gradle-9.9.4/bin/gradle.bat"), Some(None));
        assert_eq!(target("gradle-9.9.4/../x"), None);
        assert_eq!(GRADLE.url(&GRADLE.archives[0]), "https://services.gradle.org/distributions/gradle-9.9.4-bin.zip");
    }

    #[test]
    fn paths_stay_in_the_folder() {
        let target = |name| RUST.target(name);
        assert_eq!(NODE.target("node/bin/node"), Some(Some("bin/node")));
        assert_eq!(NODE.target("node/bin/npm"), Some(None));
        assert!(NODE.scripts.iter().all(|(_, script)| script.starts_with("lib/node_modules/npm/")));
        assert_eq!(NODE.starter("a.js"), "#!/bin/sh\nexec /opt/node/bin/node /opt/node/a.js \"$@\"\n");
        assert_eq!(NODE.target("node/lib/node_modules/npm/bin/npm-cli.js"), Some(Some("lib/node_modules/npm/bin/npm-cli.js")));
        assert_eq!(NODE.target("node/lib/node_modules/corepack/x.js"), Some(None));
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
                programs.retain(|p| rel != *p || !p.ends_with(".dll") && !p.ends_with(".json") && !p.ends_with(".jar") && file.mode & 0o111 == 0);
                assert!(rel.len() < 170, "{rel}");
                size += file.size;
                input.skip(file.size)
            })
            .unwrap();
            assert_eq!(size, archive.installed, "{}", archive.name);
            // Only the checksum tells a single file from a part of it.
            assert!(archive.packing == Packing::Jar || visit(toolchain, archive, half, |_, file, input| input.skip(file.size)).is_none());
        }
        // What is built later cannot be there.
        programs.retain(|p| !toolchain.builds.iter().any(|b| b.package.contains(p.trim_start_matches("bin/"))));
        assert!(programs.is_empty(), "{programs:?}");
    }
}
