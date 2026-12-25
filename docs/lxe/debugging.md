# lxe Debugging Guide

This guide documents the diagnostics that are useful while bringing up Linux
ELF64 binaries under `lxe`.

## First Checks

Start with:

```sh
lxe status
lxe repair
```

Then verify the binary path resolves inside the active Linux base:

```sh
lxe run /usr/bin/<tool> [args...]
```

The CLI prints `PT_INTERP` diagnostics before spawning:

```text
lxe run: PT_INTERP /lib64/ld-linux-x86-64.so.2 -> /System/var/lxe/rootfs/lib64/ld-linux-x86-64.so.2
```

If the target is missing, repair or reinstall the packages that provide the
dynamic loader and runtime libraries.

## Serial Log Markers

Kernel Linux-ABI diagnostics are printed on the serial console.

### Locating a fault in an LXE executable

On x86-64, a user crash report can include an `Image` line below `RIP`.
It identifies the executable or shared library by basename and gives the
file offset for that instruction. Use the same binary version and its ELF
program headers to translate the file offset to a link-time virtual address
before looking up source lines. The diagnostic uses the mapping metadata
behind `/proc/self/maps`. It skips anonymous code and skips the lookup if
the registry lock is busy.

### Unsupported Syscall

```text
lxe linux: unsupported syscall nr=<nr> rip=<rip> args=<a1>,<a2>,<a3>,<a4>,<a5>,<a6>
```

This means the Linux syscall table returned `-ENOSYS` for an unknown syscall.
Add the syscall only after checking Linux x86_64 argument order and Linux errno
semantics.

`rseq` returning `ENOSYS` is normal and intentionally quiet.

### `brk` / `sbrk`

```text
lxe linux brk: query -> 0x60d000
lxe linux brk: current=0x60d000 requested=0x62e000 delta=135168 -> 0x62e000
lxe linux brk: failed current=... requested=... delta=...
lxe linux sbrk: reject low-limit ...
lxe linux sbrk: reject high-limit ...
lxe linux sbrk: reject map-page ...
lxe linux sbrk: reject phys-oom ...
```

Use these lines when glibc reports allocation failures during dynamic loader
startup. A failed early `brk` can surface as a loader message that looks higher
level than the real kernel failure.

### `mmap`

```text
lxe linux mmap: ok addr=0x0 len=0x2000 prot=0x3 flags=0x22 fd=0xffffffff off=0x0 -> 0x100000000
lxe linux mmap: alloc failed ...
lxe linux mmap: fill failed ... errno=...
lxe linux mmap: reject anon fd ...
```

Important flag examples:

| Flags | Meaning |
| --- | --- |
| `0x22` | `MAP_PRIVATE | MAP_ANONYMOUS` |
| `0x12` | `MAP_PRIVATE | MAP_FIXED` |

For anonymous mappings, Linux `fd = -1` can arrive as either
`0xffffffffffffffff` or `0x00000000ffffffff`. Both must be accepted.

### Path Resolution / `open`

Linux `open()` and `openat()` failures print the Linux-visible path, the
translated anyOS path and the final resolved path:

```text
lxe linux open: failed errno=5 linux='/lib/x86_64-linux-gnu/libpam.so.0' translated='/System/var/lxe/rootfs/lib/x86_64-linux-gnu/libpam.so.0' resolved='/System/var/lxe/rootfs/lib/x86_64-linux-gnu/libpam.so.0'
```

Absolute symlink targets inside the Linux base are resolved relative to
`/System/var/lxe/rootfs`, not relative to the anyOS root. This keeps Debian
links such as `/lib/...` inside the Linux base.

## Common Loader Errors

### `FATAL: kernel too old`

Cause: `uname()` reported a kernel release older than glibc accepts.

Expected lxe behavior:

```text
sysname = Linux
release = 6.1.0-lxe
machine = x86_64
```

If this regresses, check `linux_uname()`.

### `missing PT_INTERP`

The CLI prints:

```text
lxe passwd: missing PT_INTERP /lib64/ld-linux-x86-64.so.2
```

Check:

```sh
ls /System/var/lxe/rootfs/lib64/
ls /System/var/lxe/rootfs/lib/x86_64-linux-gnu/
```

`lxe init` does not run runtime repair after bootstrap. If the loader is
present only as a symlink, the kernel loader must resolve that symlink inside
`/System/var/lxe/rootfs`. `lxe repair` can recreate missing loader and
SONAME symlinks, but it should not copy shared libraries over package
metadata.

### `cannot create cache for search path: Cannot allocate memory`

This is a dynamic-loader allocation failure. Check serial `brk` and `mmap`
logs directly before the message.

Known historical causes:

- high Linux PIE `brk` blocked by the low anyOS heap limit.
- anonymous `mmap` rejected because `fd = 0xffffffff` was not treated as
  Linux `-1`.

### Exit Status `127`

Usually a dynamic loader failure before the program's `main`.

Look for:

- missing interpreter.
- missing shared library.
- `uname()` compatibility failure.
- failed `brk` / `mmap`.
- rejected file-backed mapping.

### Exit Status `139`

Segmentation fault. Check:

- page fault report.
- `!ISR RSP` recovery logs.
- current Linux syscall and return path.
- stack pointer and `AT_*` auxv setup.

## Package Download Debugging

`lxe apt` downloads with `libhttp_client` when available and falls back to
`wget`.

Useful messages:

```text
lxe download: failed after 4 attempts: ...
lxe apt: downloaded package index is not gzip (... first bytes ...)
lxe apt: response looks like HTML; archive server returned an error page
lxe apt: failed to decompress package index: ...
lxe apt: checksum mismatch ...
lxe apt: invalid package size ...
lxe apt: installed marker for '<package>' failed validation; reinstalling
lxe apt: installed marker for '<package>' references missing payload '...'
```

If the first bytes are `00 00 00 00`, suspect a write/flush/filesystem issue or
a failed downloader that produced a sparse/zeroed file. If the first bytes look
like HTML, the archive returned an error page and the URL or mirror state is
wrong.

## Package Extraction Debugging

Supported `.deb` data members:

```text
data.tar.gz
data.tar.xz
```

Extraction uses `libzip_client`. Tar metadata is used for:

- regular files.
- directories.
- symlink targets.
- hardlink targets.
- mode, uid and gid best-effort.

If dynamic libraries are missing after extraction:

1. Check the package installed count.
2. Check whether the source ELF exists under `lib/x86_64-linux-gnu`.
3. Check whether the SONAME symlink exists and points to the versioned library.
4. Re-run `lxe repair` only to recreate missing symlinks, or reinstall the
   package if the versioned library itself is absent.

lxe must not materialize shared-library symlinks as regular files. If a
package symlink cannot be created or verified, fix the filesystem/VFS symlink
path and reinstall the package. Copying over SONAME links can make the dynamic
loader read the wrong ELF metadata and produces misleading version errors.

Installed package markers contain `Path:` entries for extracted payload files
and links. Validation checks that each archived payload entry still exists in
the Linux base without following a final symlink. This matters for Debian
links such as `usr/bin/touch -> /bin/touch`, where following the link from the
anyOS root would leave the Linux base. When `lxe apt` sees a marker without
payload paths, or a payload path no longer exists, it deletes the marker and
reinstalls the package. This guards against crashes, interrupted flushes,
filesystem regressions and older marker formats that claimed a package was
installed without proving its files are still present.

`lxe init` also writes `<paths/db>/bootstrap-state` after every bootstrap
seed package. The file contains `Status`, `Installed`, `Missing` and `Failed`
lines. If a rerun unexpectedly skips work, inspect this file together with the
per-package marker under `<paths/installed_db>`.

## Linux Base Debugging

Default paths:

```text
/System/var/lxe/rootfs
/System/var/lxe/cache
/System/var/lxe/db
```

Check dynamic loader:

```sh
ls /System/var/lxe/rootfs/lib64/
ls /System/var/lxe/rootfs/lib/x86_64-linux-gnu/
```

Check minimal account files when debugging `passwd`:

```sh
ls /System/var/lxe/rootfs/etc/
```

At minimum, `/etc/passwd`, `/etc/group`, `/etc/shadow`, `/etc/gshadow`, and
`/etc/nsswitch.conf` should exist. `lxe init` creates conservative seed
versions only when they are missing, because Debian maintainer scripts are not
executed during package extraction. PAM tools also need `/etc/pam.d/common-auth`,
`common-account`, `common-password`, `common-session`, and `other`; these are
seeded the same way.

## Adding a New Syscall

1. Confirm the Linux x86_64 syscall number and argument order.
2. Add the constant to `kernel/src/syscall/linux/mod.rs`.
3. Add a match arm in `dispatch`.
4. Put the implementation into the matching file under
   `kernel/src/syscall/linux/`.
5. Translate Linux structs and flags explicitly; do not cast to anyOS structs.
6. Return Linux negative errno.
7. Add serial diagnostics while developing.
8. Remove noisy success diagnostics once the path is stable.
9. Test the real binary that required the syscall.

## When to Keep a Stub

Some syscalls are safe as temporary stubs when glibc only probes them or when
the program tolerates a no-op:

- `rseq`: return `ENOSYS`.
- `madvise`: return success for hints without an effect of their own, such as
  `MADV_WILLNEED`.
- selected `prctl` options: minimal support or `EINVAL`.
- `set_robust_list`: success for single-thread startup paths.

Do not stub syscalls that mutate visible state unless the expected Linux
behavior is understood. Silent success can be worse than `ENOSYS`.
