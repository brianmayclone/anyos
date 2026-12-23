# MXE: macOS programs on anyOS

MXE runs unmodified macOS programs. It is in an early stage: command-line
programs for Intel Macs work, windowed programs do not. The design and the
rules for contributions are in [architecture.md](architecture.md). Progress is
tracked in issue #2224.

## State

| Area | State |
| --- | --- |
| Mach-O loading, C level of libSystem, threads, signals, kqueue | works for the programs below |
| jq, ripgrep, fd, bat (x86-64) | run in an anyOS guest |
| GitHub CLI (x86-64) | starts, network access needs CoreFoundation and Security |
| C++ exceptions, Objective-C, frameworks, windows | missing |
| Disk images (`.dmg`) | library reads UDIF with zlib, bzip2, LZFSE, LZMA and ADC, HFS+ and APFS; not connected to anyOS yet |
| Packages, ARM64 programs | missing |

MXE is not part of the system image yet. The guest test copies it to
`/System/mxe/bin/mxe-host` and `/System/bin/mxe`. In a terminal,
`mxe run PROGRAM [ARGUMENT...]` starts a program.

## Process type

macOS programs are processes of their own type (`MacX86_64`). The kernel
starts only the installed host for them, and only the host can be executed
again. They differ from Linux programs in three points:

- They see the native file tree, not the Linux root. `/Users/...` is the same
  file for every program.
- They can issue only the calls that the host needs. Each call requires the
  capability of its native counterpart. The list is in
  `kernel/src/syscall/linux/mac.rs`. Programs can issue calls without the
  host, so the kernel must not rely on it.
- The VFS checks owner and mode of native files for every path operation
  (`kernel/src/fs/vfs/foreign.rs`). Devices other than `null`, `zero`, `full`,
  `random`, `urandom` and the console stay closed.

`tests/mxe/access.c` tries to get around these rules as an ordinary user.

Known differences of that interface, seen by the test in the guest:
`F_SETFL` ignores `O_APPEND`, `F_SETLK` does not lock, and `wait4` can discard
a pending `SIGCHLD`. The interface test reports them as failures.

## Parts

- `libs/libmacho`: bounds-checked reader for Mach-O files, without unsafe code.
- `libs/libdmg`: read-only disk images and property lists, without unsafe code.
- `system/mxe/runtime`: `mxe-host`, a static Linux ABI program that loads the
  macOS program into its own process.
- `bin/mxe`: command that starts a program.
- `tests/mxe`: interface and access tests, built without an Apple SDK.

## Build and test

```sh
rustup target add x86_64-unknown-linux-musl
(cd libs/libmacho && cargo +stable test)
(cd libs/libdmg && cargo +stable test --features host)
(cd system/mxe/runtime && cargo +stable build --release)
sh tests/mxe/build.sh OUTPUT
```

The host also runs on Linux: `mxe-host PROGRAM [ARGUMENT...]`. `MXE_DEBUG=1`
reports loaded images and missing functions. In a guest, on a published LXE
baseline (see [compat-vms.md](../compat-vms.md)):

```sh
python3 tests/compat/mxe_guest.py --host MXE_HOST --tests OUTPUT \
  --output NEW_DIRECTORY --program jq=JQ_FOR_MACOS --command MXE
```

`MXE` is the flat binary of `bin/mxe`. Without `--command` the test uses only
the Linux environment.

`DMG_SAMPLES=FOLDER` makes the disk image test read local images as well: it
checks their checksums and damages their metadata for 20 seconds each.

Programs under test are not part of the repository.
