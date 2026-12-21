# Offline LXE base for x86-64

A fresh anyOS image can include Bash, APT, Make and GCC from Debian
Bookworm main. GCC includes the C headers and startup objects from
`libc6-dev` so programs can link against the standard C library offline.
Linux applications still download their own dependencies.
Normal images can continue to use network setup.

## Fresh x86-64 installations

Local ISO builds include the offline base by default. The first build uses
Python 3.11+, curl and dpkg-deb. It downloads the pinned archives into
`build/common-base/packages`. Set `LXE_CACHE` in CMake to reuse another
verified cache. The build rechecks the package hashes before unpacking.
The ISO carries a separate uncompressed USTAR archive to preserve Linux
names and relative symbolic links. The installer streams it directly to
the new system volume. It never imports a developer home or package cache.

The offline base includes `/etc/ssl/certs/ca-certificates.crt` before
the first Linux application starts. The builder uses the Mozilla roots
listed in the verified Debian `ca-certificates` package. An existing bundle
or selection policy takes precedence. The build host contributes no
trust anchors. The guest test checks the default CA file with OpenSSL
as a regular user, with directory and store lookups disabled.

The same installation phase creates the built-in WXE runtime on the target
and validates AXE's NativeActivity host and the Android runtime when included.
It requires no network connection. Application packages, user profiles and
optional third-party runtimes remain separate. Upgrades skip this phase.

Configure with `-DANYOS_ISO_LXE_BASE=OFF` for smaller media with on-demand
Linux setup. The public CI release script uses this option until matching
source distribution is in place. The normal disk image is unaffected.

## Test a preinstalled image

Use a Linux build host with Python 3.11+, curl, dpkg-deb and the anyOS
[shared VM prerequisites](../compat-vms.md), including FATtools for the
C fixture overlay. The shared build uses the committed tree.
The first refresh fetches pinned packages. Subsequent refreshes reuse
the verified package cache.

```sh
python3 tests/compat/common_base.py refresh
python3 tests/compat/lxe_base.py --build build/common-base/lxe \
  --output build/lxe-offline-test
```

The test boots an isolated snapshot, starts an unprivileged Linux process
without setup, checks the local package database and compiles a C program
using `stdio.h`. It checks the function symbol in the object, links the
executable and verifies its output when run as a regular user. GCC uses
the private temporary directory provisioned by the Linux user launcher.
An explicit nonempty TMPDIR takes precedence.
With `--image`, the test preserves the supplied disk and uses no C fixture.
It compiles an empty object and checks the header, startup files and linker
inputs. Use the default overlay test for linking and execution.

For a visual check, open Blender in the App Store. Its detail view should
say **LXE is ready** on first login.

## Stage a separate image

Start from an unused native build sysroot. Always use a new output directory.
Use the resulting directory as the UEFI image builder's `--sysroot`.

```sh
python3 scripts/lxe-base.py fetch --cache build/lxe-cache
python3 scripts/lxe-base.py stage --cache build/lxe-cache \
  --sysroot build/sysroot --output build/lxe-sysroot
python3 scripts/lxe-base.py sources --cache build/lxe-sources
```

Staging works offline. It verifies every cached archive by size and SHA-256,
extracts package data without running maintainer scripts and writes LXE
markers and dpkg inventory. This is a bootstrap environment. Software
depending on maintainer scripts or service startup needs separate testing.
The input LXE tree permits only native bridge files. The staged Linux root
excludes user homes, machine IDs and host resolver state. LXE generates
machine state in the guest.

## Release and update preparation

Only release maintainers should refresh the lock. Run
`python3 scripts/lxe-base.py resolve --cache build/lxe-cache` with Debian's
archive keyring installed or supply `--keyring`. This replaces the lock using
APT's authenticated Bookworm binary and source indexes and an empty package
status. Review the dependency changes. Archive the matching sources before
mirror rotation. Verify redistribution terms per package and publish the
source tree, lock and notices with any binary release.

The image carries the lock and package copyright references with hashes
under `/System/share/lxe`. The original lock digest is recorded in
`/System/var/lxe/db/bookworm/base.sha256`. For an update build, add
`--update-inputs` to `stage` to include content-addressed Debian archives
in the tree consumed by `scripts/pack_update.py`. The normal update signing
step is still required. The update packer excludes the writable Linux root.

This prepares update inputs only. Automatic package reconciliation, delta
transfer, recovery from interrupted installations and preservation of local
app changes across upgrades still require implementation and guest tests.
