//! Reviewed third-party APT snapshots for the LXE desktop installer.
//! See docs/lxe/vendor-desktops.md for sources and the update procedure.
use alloc::{format, string::String, vec::Vec};

pub(crate) struct Package {
    pub name: &'static str,
    pub version: &'static str,
    directory: &'static str,
    pub size: u32,
    pub installed_kib: u64,
    checksum: &'static str,
    pub desktop: &'static str,
    pub folder: &'static str,
    pub icon: &'static str,
    pub resource: &'static str,
    pub executable: &'static str,
    pub launcher: &'static str,
    pub dependencies: &'static str,
}

const PACKAGES: &[Package] = &[
    Package {
        name: "slack-desktop",
        version: "4.53.304",
        directory: "https://downloads.slack-edge.com/desktop-releases/linux/x64",
        size: 97199410,
        installed_kib: 144964,
        checksum: "5a454a99a48f062bc54926a1e0316b5984846db43a0bb3c418d4427c5bf6d309",
        desktop: "slack.desktop",
        folder: "lib/slack",
        icon: "slack",
        resource: "resources/app.asar",
        executable: "slack",
        launcher: "slack",
        dependencies: "libgtk-3-0 libayatana-appindicator3-1 libnotify4 libnss3 libxss1 libxtst6 xdg-utils libatspi2.0-0 libuuid1 libglib2.0-bin apt-transport-https libasound2 libgbm1 libx11-xcb1 \
            libxkbfile1 libgl1 libglx-mesa0 libgl1-mesa-dri libsecret-1-0 fonts-dejavu-core",
    },
    Package {
        name: "code",
        version: "1.151.0-1797318014",
        // Pinned target of update.code.visualstudio.com/1.151.0/linux-deb-x64/stable.
        // Verify against the signed Microsoft APT metadata as before.
        directory: "https://vscode.download.prss.microsoft.com/dbazure/download/stable/b0a88f1ae0e77a6c2f8c67a67ff4f514ab307a97",
        size: 263091182,
        installed_kib: 978900,
        checksum: "052130651145c4e2d1fb95b56af56712cdba64059d3fba89025f3feb8b08cfd4",
        desktop: "com.microsoft.VSCode.desktop",
        folder: "share/code",
        icon: "vscode",
        resource: "resources/app/package.json",
        executable: "code",
        launcher: "bin/code",
        dependencies: "libasound2 libatk-bridge2.0-0 libatk1.0-0 libatspi2.0-0 libc6 libcairo2 \
            libcups2 libcurl3-gnutls libdbus-1-3 libexpat1 libgbm1 libglib2.0-0 libgtk-3-0 \
            libnspr4 libnss3 libpango-1.0-0 libudev1 libx11-6 libx11-xcb1 libxcb1 libxcomposite1 \
            libxdamage1 libxext6 libxfixes3 libxkbcommon0 libxkbfile1 libxrandr2 xdg-utils \
            libgl1 libglx-mesa0 libgl1-mesa-dri libsecret-1-0 fonts-dejavu-core grep",
    },
    Package {
        name: "claude-desktop",
        folder: "lib/claude-desktop",
        icon: "claude-desktop",
        resource: "resources/app.asar",
        version: "19.28495.1",
        directory: "https://downloads.claude.ai/claude-desktop/apt/stable/pool/main/c/claude-desktop",
        size: 200155364,
        installed_kib: 695323,
        checksum: "ee0369ee509df6869a6181ea3cf25d0815a8fb802899ab5951b262e468f5b011",
        desktop: "com.anthropic.Claude.desktop",
        executable: "claude-desktop",
        launcher: "claude-desktop",
        dependencies: "libgtk-3-0 libnotify4 libnss3 xdg-utils libatspi2.0-0 libdrm2 libgbm1 \
            libxcb-dri3-0 libsecret-1-0 libglib2.0-bin libc6 libxtst6 libuuid1 libpipewire-0.3-0 \
            xdg-desktop-portal xdg-desktop-portal-gtk libasound2 libx11-xcb1 \
            libgl1 libglx-mesa0 libgl1-mesa-dri",
    },
    // A single program for the Terminal. The installer adds the desktop entry.
    Package {
        name: "claude-code",
        folder: "bin",
        icon: "claude-code",
        resource: "",
        version: "2.1.352-1",
        directory: "https://downloads.claude.ai/claude-code/apt/stable/pool/main/c/claude-code",
        size: 164429632,
        installed_kib: 312420,
        checksum: "a3cfc126e65a54bf9ff75e6bbe186d98d26a863c8167f9f6d86251b14a2c4707",
        desktop: "claude-code.desktop",
        executable: "claude",
        launcher: "",
        dependencies: "libc6",
    },
    Package {
        name: "chatgpt",
        folder: "lib/chatgpt",
        icon: "chatgpt",
        resource: "resources/app.asar",
        version: "26.1212.42035",
        directory: "https://persistent.oaistatic.com/codex-app-prod/linux/deb/pool/main/c/chatgpt",
        size: 534551950,
        installed_kib: 1611163,
        checksum: "fd244a5d0ca4da1b451b78ef310871e44960d15e5c05b4ba12a6adfc081c964f",
        desktop: "chatgpt.desktop",
        executable: "ChatGPT",
        launcher: "codex-launcher",
        dependencies: "libasound2 libatk-bridge2.0-0 libatk1.0-0 libatspi2.0-0 libc6 libcairo2 \
            libcups2 libdbus-1-3 libexpat1 libgbm1 libgcc-s1 libgdk-pixbuf-2.0-0 libgl1 \
            libglib2.0-0 libglib2.0-bin libgtk-3-0 libnotify4 libnspr4 libnss3 libpango-1.0-0 \
            libssl3 libstdc++6 libtss2-esys-3.0.2-0 libtss2-mu0 libtss2-tcti-device0 libudev1 \
            libusb-1.0-0 libx11-6 libx11-xcb1 libxcb-dri3-0 libxcb1 libxcomposite1 libxdamage1 \
            libxext6 libxfixes3 libxkbcommon0 libxrandr2 mesa-vulkan-drivers xdg-utils",
    },
];

pub(crate) fn lookup(name: &str) -> Option<&'static Package> {
    PACKAGES.iter().find(|p| p.name == name)
}

/// Only these programs get an icon that opens the Terminal.
pub(crate) fn runs_in_terminal(desktop: &str) -> bool {
    PACKAGES.iter().any(|p| p.is_command() && p.desktop == desktop)
}

impl Package {
    /// The archive holds the command itself, no desktop entry and no icon.
    pub fn is_command(&self) -> bool {
        self.launcher.is_empty()
    }

    /// Folders that no other package uses. They go when the application goes.
    pub fn owns_folder(&self, rel: &str) -> bool {
        let below = |folder: &str| {
            rel.strip_prefix(folder)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        (!self.is_command() && below(&format!("usr/{}", self.folder)))
            || below(&format!("usr/share/doc/{}", self.name))
    }

    pub fn command(&self) -> &'static str {
        match self.name {
            "slack-desktop" => "slack",
            _ if self.is_command() => self.executable,
            name => name,
        }
    }

    pub fn url(&self) -> String {
        if self.name == "slack-desktop" {
            return format!(
                "{}/{}/{}-{}-amd64.deb",
                self.directory, self.version, self.name, self.version
            );
        }
        format!(
            "{}/{}_{}_amd64.deb",
            self.directory, self.name, self.version
        )
    }

    pub fn payload(&self) -> Vec<String> {
        if self.is_command() {
            return alloc::vec![format!("usr/{}/{}", self.folder, self.executable)];
        }
        let mut files = alloc::vec![
            format!("usr/{}/{}", self.folder, self.executable),
            format!("usr/{}/{}", self.folder, self.resource),
            format!("usr/share/applications/{}", self.desktop),
            format!("usr/share/pixmaps/{}.png", self.icon),
        ];
        if self.executable != self.launcher {
            files.push(format!("usr/{}/{}", self.folder, self.launcher));
        }
        files
    }

    pub fn packages(&self) -> Vec<String> {
        self.dependencies
            .split_ascii_whitespace()
            .chain(["ca-certificates", "dpkg", "tar", "xz-utils"])
            .map(String::from)
            .collect()
    }

    pub fn verify(&self, bytes: u64, hash: &[u8; 32]) -> bool {
        bytes == self.size as u64
            && self.checksum.len() == 64
            && self.checksum.is_ascii()
            && hash
                .iter()
                .enumerate()
                .all(|(i, b)| u8::from_str_radix(&self.checksum[i * 2..i * 2 + 2], 16) == Ok(*b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "host")]
    #[test]
    #[ignore = "requires official .deb files in LXE_VENDOR_DIR and dpkg-deb"]
    fn vendor_archives_match() {
        use libtls::crypto::sha256::Sha256;
        use std::{fs::File, io::Read, path::PathBuf, process::Command};

        let dir = PathBuf::from(std::env::var_os("LXE_VENDOR_DIR").expect("LXE_VENDOR_DIR"));
        for app in PACKAGES {
            let path = dir.join(format!("{}.deb", app.name));
            let mut input = File::open(&path).unwrap();
            let mut digest = Sha256::new();
            let mut block = vec![0; 128 * 1024];
            let mut size = 0;
            loop {
                let n = input.read(&mut block).unwrap();
                if n == 0 {
                    break;
                }
                size += n as u64;
                digest.update(&block[..n]);
            }
            assert!(app.verify(size, &digest.finalize()));
            let inspect = |mode: &str| {
                let out = Command::new("dpkg-deb")
                    .arg(mode)
                    .arg(&path)
                    .output()
                    .unwrap();
                assert!(out.status.success());
                String::from_utf8(out.stdout).unwrap()
            };
            let control = inspect("--field");
            let field = |key| control.lines().find_map(|s| s.strip_prefix(key)).unwrap();
            assert_eq!(field("Package: "), app.name);
            assert_eq!(field("Version: "), app.version);
            assert_eq!(field("Architecture: "), "amd64");
            assert_eq!(field("Installed-Size: "), app.installed_kib.to_string());
            let packages = app.packages();
            for group in field("Depends: ").split(',') {
                assert!(
                    group.split('|').any(|dep| {
                        let name = dep.split_ascii_whitespace().next().unwrap();
                        packages.iter().any(|pkg| {
                            pkg == name
                                || (name == "libappindicator3-1"
                                    && pkg == "libayatana-appindicator3-1")
                        })
                    }),
                    "missing dependency {group}"
                );
            }
            let files = inspect("--contents");
            for expected in app.payload() {
                let suffix = format!(" ./{expected}");
                assert!(
                    files.lines().any(|row| row.ends_with(&suffix)),
                    "{expected}"
                );
            }
        }
    }

    #[test]
    fn shared_folders_stay() {
        let claude = lookup("claude-desktop").unwrap();
        assert!(claude.owns_folder("usr/lib/claude-desktop"));
        assert!(claude.owns_folder("usr/lib/claude-desktop/resources"));
        assert!(!claude.owns_folder("usr/lib/claude-desktop-other"));
        assert!(!claude.owns_folder("usr/lib"));
        let code = lookup("claude-code").unwrap();
        assert!(!code.owns_folder("usr/bin"));
        assert!(code.owns_folder("usr/share/doc/claude-code"));
        assert!(!lookup("code").unwrap().owns_folder("usr/share"));
    }

    #[test]
    fn claude_has_gl_dispatch_and_mesa() {
        let packages = lookup("claude-desktop").unwrap().packages();
        for required in ["libgl1", "libglx-mesa0", "libgl1-mesa-dri"] {
            assert!(packages.iter().any(|name| name == required), "{required}");
        }
    }

    #[test]
    fn only_commands_run_in_terminal() {
        assert!(runs_in_terminal("claude-code.desktop"));
        assert!(!runs_in_terminal("com.anthropic.Claude.desktop"));
        assert_eq!(lookup("claude-code").unwrap().command(), "claude");
        assert_eq!(lookup("slack-desktop").unwrap().command(), "slack");
        assert_eq!(lookup("code").unwrap().command(), "code");
    }

    #[test]
    fn vendor_download_locations() {
        let code = lookup("code").unwrap();
        let url = code.url();
        let release = url
            .strip_prefix("https://vscode.download.prss.microsoft.com/dbazure/download/stable/")
            .unwrap()
            .split_once('/')
            .unwrap();
        assert_eq!(release.0.len(), 40);
        assert!(release.0.bytes().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(release.1, format!("code_{}_amd64.deb", code.version));
        for id in ["claude-desktop", "claude-code", "chatgpt"] {
            let app = lookup(id).unwrap();
            assert!(app
                .url()
                .ends_with(&format!("/pool/main/c/{id}/{id}_{}_amd64.deb", app.version)));
        }
    }

    #[test]
    fn only_reviewed_amd64_packages() {
        for p in PACKAGES {
            assert!(p.url().starts_with("https://"));
            if p.name == "slack-desktop" {
                assert_eq!(p.url(), "https://downloads.slack-edge.com/desktop-releases/linux/x64/4.53.304/slack-desktop-4.53.304-amd64.deb");
            } else {
                assert!(p
                    .url()
                    .ends_with(&format!("{}_{}_amd64.deb", p.name, p.version)));
            }
            assert!(p.installed_kib * 1024 > p.size as u64);
            assert!(p.desktop.ends_with(".desktop"));
            assert!(!p.executable.contains('/'));
            assert!(p
                .packages()
                .iter()
                .all(|name| !name.starts_with('-') && !name.contains('/')));
            let hash = core::array::from_fn(|i| {
                u8::from_str_radix(&p.checksum[2 * i..2 * i + 2], 16).unwrap()
            });
            assert!(p.verify(p.size as u64, &hash));
            assert!(!p.verify(p.size as u64 - 1, &hash));
            assert!(!p.verify(p.size as u64, &[0; 32]));
        }
        assert!(lookup("https://example.invalid/app.deb").is_none());
    }
}
