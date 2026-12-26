# Kernel Configuration

anyOS keeps kernel policy configuration in `confd`, not in ad-hoc files under
`/System/etc`. The kernel itself only exposes mechanisms such as syscalls and
memory-management primitives. Early userspace owns policy decisions.

## Ownership

- **Owner:** `/System/init`
- **Registry scope:** `system`
- **Namespace:** `kernel`
- **Backend:** `confd`

`/System/init` waits until `confd` is ready, registers the `kernel` manifest,
reads the effective values, and then applies the requested policy through normal
kernel syscalls.

There is intentionally no `/System/etc/swap.conf`. A future read-only `/etc`
projection may expose selected `confd` values for compatibility, but `confd`
remains authoritative.

## Swap

Swap configuration lives under `system/kernel/swap`.

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `kernel/swap/enabled` | bool | `true` | Enable the configured swap file during early init. |
| `kernel/swap/path` | string | `/swap` | Absolute path to the swap backing file. |
| `kernel/swap/size_mb` | int | `256` | Desired fixed swap file size in MiB. Clamped by init to 8..2047 MiB. |

Boot behavior:

1. The kernel starts `amid` and `confd` before the desktop/text-mode stack.
2. The compositor starts `/System/init`.
3. `init` waits for `confd` readiness.
4. `init` registers the `kernel` manifest and ensures defaults exist.
5. With swap enabled, `init` calls `SYS_SWAPON` with the configured path
   and the requested size in MiB encoded as `0x80000000 | size_mb`.
6. With swap disabled, `init` calls `SYS_SWAPOFF` for the configured path.
7. The service manager runs `svc start-all --boot`.

### Storage and lifetime

On the root exFAT volume, the native preparation request reserves the full
file size in the allocation bitmap. The file is owned by root with anyOS
mode `0x300`. Its exFAT ValidDataLength stays zero. Ordinary file reads
therefore return zeros, even after a reboot. Only the pager uses the pinned
physical extents. Raw disk access can still recover page data. Use a trusted
storage device because swap is unencrypted.

A fresh reservation writes allocation metadata before publishing the entry.
When resizing, the kernel reserves a replacement before releasing the old
allocation. This requires enough free space for the new size. An unchanged
file is reused. Other filesystems use the existing file-backed I/O path.

The pager reserves slot zero. Each other slot becomes readable only after
a complete page write. Forked processes may share the same immutable image
until the last mapping releases it. Active transfers prevent slot reuse.
The kernel discards all slot state at reboot.

### Kernel interface

- Native `SYS_SWAPON(path, 0)` attaches an existing regular file, including
  a previously disabled private exFAT stream. The preparation flag requires
  root and accepts sizes from 8 through 2047 MiB. Linux swapon flags cannot
  trigger native file preparation.
- `SYS_SWAPOFF(path)` requires all slots to be free. It leaves the file in place.
- `SYS_SYSINFO` and Linux-compatible `/proc/meminfo` report swap usage.

### Regression test

After building the system image, run the storage regression in a disposable guest.

```sh
python3 tests/compat/run.py --tcg --swap-recovery --keep-image
```

This includes the 768 MiB pressure test for native and LXE paging, swapoff
while busy, reactivation, fork and page contents. Between boots the runner
checks the on-disk entry, permissions, allocation bitmap and contents of
slot one. On reboot QEMU blkdebug injects one write error and one read
error on slot 200. The runner requires an AHCI retry for each command,
successful readback and the same extent after shutdown.

To repeat just the read-only disk check, use
`python3 tests/compat/check_swap.py <workdir>/guest.img` with the directory
printed by the runner.
