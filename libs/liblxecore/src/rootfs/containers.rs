//! First settings for Podman. Its own defaults need overlayfs and a network
//! bridge, which LXE does not have. A file of the user always wins.

/// Every image layer is a plain directory, so it stays an ordinary file tree.
const STORAGE: &str = "[storage]
driver = \"vfs\"
runroot = \"/run/containers/storage\"
graphroot = \"/var/lib/containers/storage\"
";

/// Containers share the network with anyOS. `--network none` cuts one off.
const ENGINE: &str = "[containers]
netns = \"host\"
cgroups = \"disabled\"

[engine]
events_logger = \"file\"
";

pub(crate) fn defaults(rootfs: &str) {
    super::ensure_rootfs_file(rootfs, "/etc/containers/storage.conf", STORAGE.as_bytes(), 0o644);
    super::ensure_rootfs_file(rootfs, "/etc/containers/containers.conf", ENGINE.as_bytes(), 0o644);
}
