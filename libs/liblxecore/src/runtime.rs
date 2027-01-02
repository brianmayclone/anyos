use crate::config::LxeConfig;
pub use crate::elf::header::is_x86_64_executable;

/// Settings of anyOS that can change after lxed prepared the root: the name
/// server when DHCP completes or renews, and the time zone. Packages can bring
/// or remove the Vulkan drivers.
pub fn refresh_settings(config: &LxeConfig) {
    crate::rootfs::resolver::refresh(&config.rootfs);
    crate::rootfs::timezone::refresh(&config.rootfs);
    crate::rootfs::graphics::refresh(&config.rootfs);
}

pub use crate::rootfs::restart::{delete_last_run, forget_last_run};

pub fn prepare_rootfs(config: &LxeConfig) {
    crate::rootfs::ensure_rootfs_layout(config);
    crate::rootfs::helpers::refresh(&config.rootfs);
    crate::rootfs::repair_rootfs_runtime(&config.rootfs);
    // Import packages installed before desktop integration was available.
    if !crate::desktop::sync(config, false) {
        anyos_std::println!("lxed: could not publish all desktop applications");
    }
    anyos_std::fs::sync();
}

/// Another version than the reviewed one is installed.
pub fn update_available(config: &LxeConfig, name: &str) -> bool {
    let Some(app) = crate::vendor::lookup(name) else {
        return false;
    };
    let Some(record) = installed_package_path(config, name) else {
        return false;
    };
    anyos_std::fs::read_to_string(&record).is_ok_and(|text| {
        text.lines()
            .find_map(|line| line.strip_prefix("Version: "))
            .is_some_and(|version| version.trim() != app.version)
    })
}

/// Resolve a Debian package's installation marker without running repair or
/// modifying the package database. Reject option strings and path components.
pub fn installed_package_path(config: &LxeConfig, name: &str) -> Option<alloc::string::String> {
    if name.len() < 2
        || !name.as_bytes()[0].is_ascii_alphanumeric()
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+.-".contains(&b))
    {
        return None;
    }
    Some(crate::package::installed_package_path(
        config,
        name,
        &config.rootfs,
    ))
}
