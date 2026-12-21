# Shared anyOS test desktops

One coordinator publishes the UEFI disks for a test round. Every VM starts from
the same read-only build. Its writes belong to a disposable snapshot or a
private qcow2 overlay. The desktop, kernel and system libraries therefore have
one known revision, even when several application builds are under test.

## Start a test

Read `build/common-base/current/manifest.json` before starting. Include its
commit and the names of injected files in the result. Both sparse disks have 16 GiB of logical capacity for large installers. The normal baseline
includes the Debian package set for LXE. Use `clean` for tests of the first
installation. If the manifest is missing or behind the agreed revision, ask
the coordinator to refresh the baseline once for everyone.

For an unmodified boot use `linux_gui.boot(args, disk, fresh=True)` with
`disk = Path("build/common-base/current/anyos-uefi.img")`. This opens a
temporary QEMU snapshot. For a test with additional files install FATtools
once in the test environment and create an overlay in a new directory.

```sh
uv pip install --target build/common-base/python FATtools==1.1.23
mkdir -p build/test-run
python3 tests/compat/common_base.py overlay build/test-run/vm.qcow2 \
  --put build/sysroot/Applications/Surf.app/Surf /Applications/Surf.app/Surf
qemu-img info build/test-run/vm.qcow2
```

Pass the overlay to the same boot helper. It detects qcow2 by its header.
Use QEMU with `format=qcow2` and without `-snapshot` to persist changes
between boots. Never boot a published raw disk writable. The overlay contains
an absolute path to the versioned parent, so switching `current` cannot
change a running test. Remove only the test's own overlay after shutdown.

The LXE GUI harness accepts `--build build/common-base/current` to stage
its probes directly into an overlay. This mode expects a preparation function
that adds files to an empty tree. Tests that inspect raw disk offsets, replace
a kernel, remove system files or change the partition layout need separate
handling. Keep tests of the image builder distinct from application tests.

## Refresh a test round

Use a Linux build host with Python 3.11+, Git, QEMU utilities and the anyOS
build dependencies, including the sibling CoreFS checkout. Run from the
repository root with the usual toolchain environment.

```sh
mkdir -p build/common-base
python3 tests/compat/common_base.py refresh >build/common-base/refresh.log 2>&1
cat build/common-base/current/manifest.json
```

Refresh serializes concurrent requests, fetches main and uses a detached
worktree. For rounds that include local kernel or application commits, use
`python3 tests/compat/common_base.py refresh --integrated`. This builds the
committed HEAD only after checking that it includes the fetched main branch.
Uncommitted edits stay out of the shared image. Before launch, the GUI harness
checks the backing chain and reports the manifest commit. Recreate stale
overlays on the new base and migrate only application data. Existing guests
keep their original disks until shutdown.

An unchanged revision reuses the published disk. Pass `--force`
when changing the toolchain, CoreFS checkout or CMake definitions. Use
`-DNAME=VALUE` for local CMake paths. `--clean` selects a minimal update
without downloading the LXE package set. A normal refresh stages the locked
packages from a verified cache and publishes both variants.

Keep old versions while any overlays reference them. The VM cache is local
build output. A public release also needs its corresponding source archives,
license review and a tested update path.

## Inspect disk usage

Run `python3 tests/compat/disk_usage.py` to see allocated guest disk space
by build directory. Pass a test directory to narrow the scan. The report
counts sparse files by allocated blocks, counts hard links once and skips
symlinks. An incomplete scan returns a nonzero status. The totals include
active guests, installation media and backing disks. They do not measure
reclaimable space. The command never deletes files.

Use `python3 tests/compat/disk_usage.py --retention` for a dry run. Successful
shared-base snapshots staged and booted by `linux_gui` become candidates after
48 hours. A sibling `.anyos-run.json` receipt records the owner, disk identity,
pinned parent, creation time and boot outcome. A failed or interrupted boot
stays protected. Persistent boots, manually created common-base overlays and
untracked disks are excluded. To keep a snapshot, create an empty file named
`guest.img.keep` beside `guest.img`.

The report checks local qcow2 backing links in the scanned tree. It cannot
account for guests started outside the helper or descendants elsewhere.
Check those separately. A partial scan suppresses the candidate list. No
disks, receipts, logs or screenshots are removed by this command.
