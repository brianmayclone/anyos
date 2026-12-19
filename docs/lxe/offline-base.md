# Offline LXE base for x86-64

A fresh anyOS image can include Bash, APT, Make and GCC from Debian
Bookworm main. Linux applications still download their own dependencies.
Normal images can continue to use network setup.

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
without setup, checks the local package database and compiles a C function.
It checks the resulting object for the function symbol. The compiler uses
the private temporary directory provisioned by the Linux user launcher.
An explicit nonempty TMPDIR takes precedence.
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
