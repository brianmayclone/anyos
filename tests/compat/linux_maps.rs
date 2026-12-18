extern crate alloc;
#[path = "../../kernel/src/memory/vma/linux_maps.rs"]
mod maps;

// This host harness compiles the map registry without the kernel VFS.
// Model the shared inode lifetime that Maps retains across fork.
#[cfg(target_arch = "x86_64")]
mod fs {
    pub mod vfs {
        pub mod shm {
            pub type Executable = alloc::sync::Arc<()>;
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[test]
fn fork_retains_anonymous_executable_until_last_map_drops() {
    use alloc::sync::Arc;
    let mut parent = maps::Maps::default();
    let inode = Arc::new(());
    let weak = Arc::downgrade(&inode);
    parent.executable = Some(inode);
    let child = parent.clone();
    drop(parent);
    assert!(weak.upgrade().is_some());
    drop(child);
    assert!(weak.upgrade().is_none());
}
