# File version probes (#3203)

Run the synthetic checks without a guest from the repository root.

    python3 -m unittest discover -s tests/storage -p 'test_version*.py'

These fixtures test the checkers. They do not measure performance or show that
a kernel implements versioning.

## Power loss

Use an isolated save by rename over a regular file, a dedicated target folder,
no hard links, and an initially empty version store. Start recording with the
old bytes already synced. Reuse the QEMU blklogwrites setup from
`tests/compat/linux_power_cut.py`. Supply the **partition** as it was before
the run and its byte offset in the whole-disk log. For a small whole-file
version run both ordered replay and the additional cache check.

    python3 tests/storage/version_cuts.py partition.img writes.log /Users/root/cuts/a.txt old new --start "$OFFSET" --require-version --reorder

The first bad sector stops the check. First inspect the raw volume, before
any mount or repair. The cache check adds each pending sector individually
to the durable state. It cannot cover arbitrary subsets. The ownership scan
covers the target, its siblings, ancestor directories and version store.
Run a separate filesystem check for unrelated trees. In-place multi-sector
writes and truncate followed by write do not form one atomic rename.
Deltas and recovery of open deltas need separate checks.

## Space pressure

Use a disposable, quiet test volume, never the active system disk. Read the
allocation bitmap independently at each synchronized checkpoint. See
`version_space.py` for operations and `test_version_space.py` for report fields.
The report checker consumes measurements, it does not fill the disk itself.

    python3 tests/storage/version_space.py report.json

## Throughput

Use a pinned common base and a flat kernel for each revision. With a shared
base put its common-base/python directory on PYTHONPATH. Build the probe
from a checkout with the version API, also for the baseline run. The baseline
path does not call that API. Run one sample per
fresh output directory, one VM at a time. Save the first probe and provide
it via `--probe` on all subsequent runs.

    python3 tests/storage/version_speed.py measure --base "$BASE" --kernel "$BEFORE" --role before --output build/b1
    python3 tests/storage/version_speed.py measure --base "$BASE" --kernel "$AFTER" --role after --output build/a1 --probe build/b1/versionspeed

Repeat in alternating order. Keep load and guest configuration constant.
The candidate enables versioning through the native API on each private boot.
After the cold boot the probe requires exactly one version per file and checks
all first-generation bytes through LIST and OPEN outside the timed interval. The guest times
64 MiB sequentially and 1024 files of 4096 bytes, both initial creation and
a second generation via truncation. Times include close and final sync.
Readback is outside the timing and repeated after a cold boot.

    python3 tests/storage/version_speed.py compare build/{b1,a1,a2,b2,b3,a3}/sample.json

For each workload the median paired throughput must be at least 97% of
baseline. These tests are separate from stress under competing writers.

## Everything in one guest

`version_guest.py` needs the base image, a flat kernel and an empty folder for
its output:

    tests/storage/version_guest.py full --base BASE --kernel FLAT --output DIR
    tests/storage/version_guest.py cuts --base BASE --kernel FLAT --output DIR
    tests/storage/version_guest.py speed --base BASE --kernel FLAT --output DIR

- `full` fills the disk to the last byte that is reported as free. Versions have
  to make room, those that are open and the copies of an update have to stay.
- `cuts` saves all the time, and then looks at the disk as it was at random
  writes.
- `speed` replaces files with versions and twice without, in changing order,
  within one start. The two without show what the load of the host does to a
  result. It passes only if the 95 % interval of the median lies above 97 %, and
  says so if the load allows no answer. Use an output folder on a memory disk:
  it takes about 4 GB. The disk of the
  guest does not wait for flushes, so their cost is not part of the result.

## Terminal client

Build the matching kernel and `versions` command, then choose a new output
directory. The command creates a private overlay and enables versioning
only in that guest. It needs a root session and a writable exFAT home volume.

    python3 tests/storage/version_client.py --base build/common-base/current --kernel build/kernel.bin --versions build/sysroot/System/bin/versions --output build/client-test

The guest checks list, cat, save, restore and delete, including a Unicode
file name, an occupied destination and an open 17 MiB file. Check for
`VC3203 COMMANDS_OK` and `VC3203 READBACK_OK`. The latter compares two
files after sync and shutdown. `VC3203 PREVIEW_READY` only indicates that
a separate fixture for manual Finder checks was prepared.
