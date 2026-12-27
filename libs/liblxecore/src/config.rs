use alloc::string::String;
use alloc::vec::Vec;
use libconf_schema::{
    default_int, default_string, manifest, migration_int, migration_string, RegistryScope,
    ServiceSchema,
};

use crate::installation::Installation;

const INSTALLATION: &str = "state/installation";
const DEFAULT_ROOT: &str = "/System/var/lxe";
const DEFAULT_ROOTFS: &str = "/System/var/lxe/rootfs";
const DEFAULT_CACHE: &str = "/System/var/lxe/cache/bookworm";
const DEFAULT_DB: &str = "/System/var/lxe/db/bookworm";
const DEFAULT_INSTALLED_DB: &str = "/System/var/lxe/db/bookworm/installed";
const DEFAULT_APT_BASE: &str = "http://deb.debian.org/debian";
const DEFAULT_APT_DIST: &str = "bookworm";
const DEFAULT_APT_COMPONENT: &str = "main";
pub(crate) mod linux;
use linux::DEFAULT_APT_ARCH;
const DEFAULT_WGET: &str = "/System/bin/wget";
const DEFAULT_DOWNLOAD_ATTEMPTS: i64 = 4;
const DEFAULT_DOWNLOAD_JOBS: i64 = 4;
const DEFAULT_INDEX_REQUIRED_PACKAGES: &str =
    "apt,apt-utils,base-files,base-passwd,bash,ca-certificates,coreutils,dash,debian-archive-keyring,diffutils,dialog,findutils,grep,gzip,libc-bin,libc6,libgcc-s1,libpam-runtime,libstdc++6,login,ncurses-base,passwd,sed,tar,xz-utils,zlib1g";
// Contains all packages that Debian marks as essential, since others use them
// without naming them.
const DEFAULT_BOOTSTRAP_SEED: &str =
    "base-files,base-passwd,libc-bin,libc6,libgcc-s1,libstdc++6,zlib1g,apt,apt-utils,debian-archive-keyring,ca-certificates,dash,bash,coreutils,diffutils,dialog,findutils,grep,gzip,sed,tar,xz-utils,ncurses-base,libpam-runtime,login,passwd,libcom-err2,mc,procps,htop,bsdutils,debianutils,hostname,init-system-helpers,mount,ncurses-bin,perl-base,sysvinit-utils,tzdata,util-linux";
// Prebuilt offline development images include the compiler and headers.
// Desktop setup must not require unpacking them onto the runtime volume.
const OFFLINE_DEVELOPMENT_SEED: &str = "gcc,libc6-dev,make";

fn bootstrap_seed(csv: &str) -> Vec<String> {
    // Older Store, lxed and Manager builds may already have registered
    // the combined default. Preserve customized lists on upgrades.
    let old_default = csv.strip_prefix(DEFAULT_BOOTSTRAP_SEED)
        .and_then(|tail| tail.strip_prefix(','))
        == Some(OFFLINE_DEVELOPMENT_SEED);
    parse_csv(if old_default { DEFAULT_BOOTSTRAP_SEED } else { csv })
}

const LXE_DIRS: &[&str] = &["paths", "apt", "bootstrap", "tools", "state"];
const LXE_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] = &[
    default_string("paths/root", DEFAULT_ROOT),
    default_string("paths/rootfs", DEFAULT_ROOTFS),
    default_string("paths/cache", DEFAULT_CACHE),
    default_string("paths/db", DEFAULT_DB),
    default_string("paths/installed_db", DEFAULT_INSTALLED_DB),
    default_string("apt/base_url", DEFAULT_APT_BASE),
    default_string("apt/suite", DEFAULT_APT_DIST),
    default_string("apt/component", DEFAULT_APT_COMPONENT),
    default_string("apt/arch", DEFAULT_APT_ARCH),
    default_string(
        "apt/index_required_packages_csv",
        DEFAULT_INDEX_REQUIRED_PACKAGES,
    ),
    default_int("apt/download_attempts", DEFAULT_DOWNLOAD_ATTEMPTS),
    default_int("apt/download_jobs", DEFAULT_DOWNLOAD_JOBS),
    default_string("bootstrap/packages_csv", DEFAULT_BOOTSTRAP_SEED),
    default_string("tools/wget", DEFAULT_WGET),
];
const LXE_MIGRATIONS: &[libconf_schema::MigrationStep<'static>] = &[
    migration_string(2, "paths/cache", DEFAULT_CACHE),
    migration_string(2, "paths/db", DEFAULT_DB),
    migration_string(2, "paths/installed_db", DEFAULT_INSTALLED_DB),
    migration_string(2, "apt/base_url", DEFAULT_APT_BASE),
    migration_string(2, "apt/suite", DEFAULT_APT_DIST),
    migration_string(
        2,
        "apt/index_required_packages_csv",
        DEFAULT_INDEX_REQUIRED_PACKAGES,
    ),
    migration_string(2, "bootstrap/packages_csv", DEFAULT_BOOTSTRAP_SEED),
    migration_string(
        3,
        "apt/index_required_packages_csv",
        DEFAULT_INDEX_REQUIRED_PACKAGES,
    ),
    migration_string(3, "bootstrap/packages_csv", DEFAULT_BOOTSTRAP_SEED),
    migration_string(4, "bootstrap/packages_csv", DEFAULT_BOOTSTRAP_SEED),
    migration_string(5, "bootstrap/packages_csv", DEFAULT_BOOTSTRAP_SEED),
    migration_int(6, "apt/download_jobs", DEFAULT_DOWNLOAD_JOBS),
    migration_string(
        7,
        "apt/index_required_packages_csv",
        DEFAULT_INDEX_REQUIRED_PACKAGES,
    ),
    migration_string(7, "bootstrap/packages_csv", DEFAULT_BOOTSTRAP_SEED),
    migration_string(
        8,
        "apt/index_required_packages_csv",
        DEFAULT_INDEX_REQUIRED_PACKAGES,
    ),
    migration_string(8, "bootstrap/packages_csv", DEFAULT_BOOTSTRAP_SEED),
    migration_string(
        9,
        "apt/index_required_packages_csv",
        DEFAULT_INDEX_REQUIRED_PACKAGES,
    ),
    migration_string(9, "bootstrap/packages_csv", DEFAULT_BOOTSTRAP_SEED),
    migration_string(
        10,
        "apt/index_required_packages_csv",
        DEFAULT_INDEX_REQUIRED_PACKAGES,
    ),
    migration_string(10, "bootstrap/packages_csv", DEFAULT_BOOTSTRAP_SEED),
    migration_string(
        11,
        "apt/index_required_packages_csv",
        DEFAULT_INDEX_REQUIRED_PACKAGES,
    ),
    migration_string(11, "bootstrap/packages_csv", DEFAULT_BOOTSTRAP_SEED),
    migration_string(
        12,
        "apt/index_required_packages_csv",
        DEFAULT_INDEX_REQUIRED_PACKAGES,
    ),
    migration_string(12, "bootstrap/packages_csv", DEFAULT_BOOTSTRAP_SEED),
    migration_string(13, "bootstrap/packages_csv", DEFAULT_BOOTSTRAP_SEED),
];
const LXE_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "services/lxe",
    RegistryScope::System,
    14,
    LXE_DIRS,
    LXE_DEFAULTS,
    LXE_MIGRATIONS,
);
const LXE_SCHEMA: ServiceSchema<'static> = ServiceSchema::new("lxe", &LXE_MANIFEST);

#[derive(Clone)]
pub struct LxeConfig {
    pub root: String,
    pub rootfs: String,
    pub cache: String,
    pub db: String,
    pub installed_db: String,
    pub apt_base: String,
    pub apt_dist: String,
    pub apt_component: String,
    pub apt_arch: String,
    pub wget: String,
    pub download_attempts: u8,
    pub download_jobs: u8,
    pub index_required_packages: Vec<String>,
    pub bootstrap_seed: Vec<String>,
}

impl LxeConfig {
    pub fn defaults() -> Self {
        Self {
            root: String::from(DEFAULT_ROOT),
            rootfs: String::from(DEFAULT_ROOTFS),
            cache: String::from(DEFAULT_CACHE),
            db: String::from(DEFAULT_DB),
            installed_db: String::from(DEFAULT_INSTALLED_DB),
            apt_base: String::from(DEFAULT_APT_BASE),
            apt_dist: String::from(DEFAULT_APT_DIST),
            apt_component: String::from(DEFAULT_APT_COMPONENT),
            apt_arch: String::from(DEFAULT_APT_ARCH),
            wget: String::from(DEFAULT_WGET),
            download_attempts: DEFAULT_DOWNLOAD_ATTEMPTS as u8,
            download_jobs: DEFAULT_DOWNLOAD_JOBS as u8,
            index_required_packages: parse_csv(DEFAULT_INDEX_REQUIRED_PACKAGES),
            bootstrap_seed: parse_csv(DEFAULT_BOOTSTRAP_SEED),
        }
    }

    /// Launching an installed program only needs the runtime paths.
    /// lxed registers and migrates the schema and supplies the active paths
    /// with the run lease. Fall back to full setup on an uninitialized base.
    pub fn launch_paths() -> Self {
        let (Some(root), Some(rootfs)) = (
            LXE_SCHEMA.read_string("paths/root"),
            LXE_SCHEMA.read_string("paths/rootfs"),
        ) else {
            return Self::load();
        };
        if root.trim().is_empty() || rootfs.trim().is_empty() {
            return Self::load();
        }
        let mut cfg = Self { root, rootfs, ..Self::defaults() };
        #[cfg(target_arch = "aarch64")]
        read_confd_string("apt/arch", &mut cfg.apt_arch);
        cfg.normalize();
        cfg
    }

    /// The state that lxed keeps for all programs.
    pub fn installation() -> Option<Installation> {
        Installation::from_name(&LXE_SCHEMA.read_string(INSTALLATION)?)
    }

    /// Only for lxed. False if the registry did not take it.
    pub fn store_installation(state: Installation) -> bool {
        LXE_SCHEMA.write_string(INSTALLATION, state.name()).is_ok()
    }

    pub fn load() -> Self {
        let mut cfg = Self::defaults();
        let _ = LXE_SCHEMA.register();
        cfg.read_confd_strings();
        cfg.read_confd_numbers();
        cfg.normalize();
        cfg
    }

    /// Signed by Debian, with the digest of the package index.
    pub fn release_file(&self) -> String {
        alloc::format!("{}/debian-{}-InRelease", self.cache, self.apt_dist)
    }

    pub fn package_index_txt(&self) -> String {
        alloc::format!(
            "{}/debian-{}-{}-Packages",
            self.cache,
            self.apt_dist,
            self.apt_arch
        )
    }

    /// The name of the package index in the signed file.
    pub fn package_index_name(&self) -> String {
        alloc::format!("{}/binary-{}/Packages", self.apt_component, self.apt_arch)
    }

    pub fn release_path(&self, name: &str) -> String {
        alloc::format!("{}/dists/{}/{}", self.apt_base, self.apt_dist, name)
    }

    pub fn release_url(&self) -> String {
        self.release_path("InRelease")
    }

    fn read_confd_strings(&mut self) {
        read_confd_string("paths/root", &mut self.root);
        read_confd_string("paths/rootfs", &mut self.rootfs);
        read_confd_string("paths/cache", &mut self.cache);
        read_confd_string("paths/db", &mut self.db);
        read_confd_string("paths/installed_db", &mut self.installed_db);
        read_confd_string("apt/base_url", &mut self.apt_base);
        read_confd_string("apt/suite", &mut self.apt_dist);
        read_confd_string("apt/component", &mut self.apt_component);
        read_confd_string("apt/arch", &mut self.apt_arch);
        read_confd_string("tools/wget", &mut self.wget);
        if let Some(v) = LXE_SCHEMA.read_string("apt/index_required_packages_csv") {
            let parsed = parse_csv(&v);
            if !parsed.is_empty() {
                self.index_required_packages = parsed;
            }
        }
        if let Some(v) = LXE_SCHEMA.read_string("bootstrap/packages_csv") {
            let parsed = bootstrap_seed(&v);
            if !parsed.is_empty() {
                self.bootstrap_seed = parsed;
            }
        }
    }

    fn read_confd_numbers(&mut self) {
        if let Some(v) = LXE_SCHEMA.read_i64("apt/download_attempts") {
            if v > 0 && v <= u8::MAX as i64 {
                self.download_attempts = v as u8;
            }
        }
        if let Some(v) = LXE_SCHEMA.read_i64("apt/download_jobs") {
            if v > 0 && v <= u8::MAX as i64 {
                self.download_jobs = v as u8;
            }
        }
    }

    fn normalize(&mut self) {
        trim_trailing_slashes(&mut self.root);
        trim_trailing_slashes(&mut self.rootfs);
        trim_trailing_slashes(&mut self.cache);
        trim_trailing_slashes(&mut self.db);
        trim_trailing_slashes(&mut self.installed_db);
        trim_trailing_slashes(&mut self.apt_base);
        if self.download_attempts == 0 {
            self.download_attempts = DEFAULT_DOWNLOAD_ATTEMPTS as u8;
        }
        if self.download_jobs == 0 {
            self.download_jobs = DEFAULT_DOWNLOAD_JOBS as u8;
        }
    }
}

fn read_confd_string(path: &str, target: &mut String) {
    if let Some(value) = LXE_SCHEMA.read_string(path) {
        if !value.trim().is_empty() {
            *target = value;
        }
    }
}

fn parse_csv(raw: &str) -> Vec<String> {
    let mut values = Vec::new();
    for part in raw.split(',') {
        let value = part.trim();
        if !value.is_empty() {
            values.push(String::from(value));
        }
    }
    values
}

fn trim_trailing_slashes(value: &mut String) {
    while value.len() > 1 && value.ends_with('/') {
        value.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_setup_omits_development_packages_even_with_legacy_defaults() {
        let desktop = LxeConfig::defaults().bootstrap_seed;
        assert!(desktop.iter().any(|name| name == "apt"));
        for tool in ["gcc", "libc6-dev", "linux-libc-dev", "make"] {
            assert!(!desktop.iter().any(|name| name == tool));
        }
        let legacy = alloc::format!("{DEFAULT_BOOTSTRAP_SEED},gcc,libc6-dev,make");
        assert_eq!(bootstrap_seed(&legacy), desktop);
        let custom = alloc::format!("{legacy},git");
        assert_eq!(bootstrap_seed(&custom), parse_csv(&custom));
        assert_eq!(bootstrap_seed("apt,gcc,make"), parse_csv("apt,gcc,make"));
    }
}
