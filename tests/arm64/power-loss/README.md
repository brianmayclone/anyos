# Loss of power while files are written

`writer.c` is a static Linux program. It first checks every file of the run
before, then writes `name.tmp`, renames it to `name` and deletes other files
without end. `CRASH ACK slot generation` on the serial line means that a
`sync` for this file has returned, so it must be there after the next start,
the same or newer.

1. Build it with `gcc -O2 -static writer.c` and start it in the guest as a Linux
   program that can write to `/data`.
2. End QEMU with `kill -9` after some `CRASH ACK` lines.
3. Check the image: `python3 exfat_check.py anyos.img`. It only reads. It reports
   clusters with two owners, used clusters that are marked free, broken chains
   and damaged entry sets. Marked clusters without an owner are only a loss of
   space and no error.
4. Start the same image again. `CRASH BAD`, a missing file or an older one than
   acknowledged is an error.

Ending QEMU keeps the cache of the host. This tests the order of the writes, not
the flush of the drive.

Known: a cut in the middle of a rename leaves both names on the same clusters.
About one cut in eight hits it. Deleting the old name then frees clusters that
the new one still uses.
