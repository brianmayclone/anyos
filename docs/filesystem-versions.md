# File versions and update copies on exFAT

Design for #3203. A file in scope keeps its earlier contents. Nobody sees them in a folder, only in the
properties of the file. Update copies hold replaced system files until the new system has started.
On since the power-failure, full-disk and speed tests passed. Code: `kernel/src/fs/exfat/versions/`.

## On the disk

`/.anyos-versions` (hidden, system, mode of root) has 16 folders `0` to `f`. A version is a normal exFAT file in
there, `HHHHHHHH.SSSSSSSS`: history and sequence number. It owns its clusters alone, so Windows, Linux and
fsck see a valid volume and never reuse them. Its entry keeps owner, mode and time of change of the content.
The access time says when it became a version. `links::hidden` covers this folder for every layer, from the mount on and also if it does not exist.

The file names its history in reserved bytes 16 to 19 of its stream entry (0: none). The number always has its top bit
set: `recover_links` reads these bytes of a half stored name as a cluster, and no cluster has such a number. A rename, a moved folder and the
trash therefore keep it. If another system clears the bytes, the versions expire by age. No number
is used twice: the first place of `pending` tells which ones are not reserved yet.

## Handing over a chain

Today a replaced or emptied file gives its clusters to `free_when_forgotten`, which waits until the medium has
the changed entry. Versions use the same queue:

1. A record of the hand-over (chain, history, old entry) goes into `/.anyos-versions/pending`, 128 bytes with a checksum within one sector.
   It is data, so the writeback stores it before any entry of the same pass.
2. The entry of the file changes as it does now. In the same write it takes the number of its history, and the low 16 bits of the number of this version
   (bytes 6 and 7 of the stream entry).
3. When that pass is durable, the next `flush_metadata` adds the entry of the version. Once that is durable, the record is cleared.

No extra flush is needed, except when a folder of the store grows, and when half of the 1023 records are in use: then the waiting versions get their entries first, or a burst of changes would lose versions. Otherwise they get them together, when 64 wait or after five seconds: one by one they would cost a quarter more writes when programs save file by file. Power loss before 2: old file. After 2: new file. A mount that finds records walks the
volume once, as `recover_links` does. A record counts only if the entry of the file already has its number or a later one: otherwise the change never
arrived, and its chain may be incomplete. Then the version is added, unless an entry still owns the chain. Two entries never own one chain, and no version of a
change that arrived is lost. Clusters of changes that never arrived can stay marked as used, as with new files today. If step 3 finds no room, the record keeps the chain and it is tried again. If it fails otherwise without an unclear write, the chain is freed; after an unclear one it
stays used until the entry is known to be absent. A record that could not be written or cleared keeps its place, and until it is cleared no change makes a version. A version whose entry cannot be removed stays listed, but counts as used. Step 3 never reclaims space for itself, and never runs inside `make_room`. Saving never fails
because of a version. Chains in this queue are counted on their own, not as `freed`.

The raw medium is valid after every cut, without a repair: that is why the version entry never comes first. The promise "old or new" holds for
one rename. A program that empties a file and writes it again does two changes, and overwriting several sectors was never one step. Both stay
as they are today, also if there is no room for a version. Then the version is what brings the old content back: emptying a file keeps its
last content also within one edit, as a spare that the next emptying replaces. There is none if the disk
is full or has an error: saving goes on as without versions.

| Change | What happens |
| --- | --- |
| Rename over the file, open with truncation, truncate to 0 | Hand over the chain, no copy |
| Overwrite inside, shorten | Up to 64 MiB: copy the old content before the first change, once while the file is open. Larger: no version |
| New file that is completed at its beginning | No version: it was empty when it was opened |
| Replaced while somebody has it open | Up to the limit of `shm` a copy in memory serves the open file, and this is a normal hand-over. A larger one is an object of `.anyos-links`, handed over in `release_objects` after the last close. Lost if the power fails before |
| Append | No version, the old content is still there |
| Delete | The history goes too. The trash is a rename and keeps it |

`write_detached` makes the copy while it holds the gate of the file, after `settle_overwriters` and before it gives the gate up for a
direct overwrite. Shared mappings of files are written back through it as well; each time the file is opened anew, so there the 60 seconds limit the copies. It copies in parts of 1 MiB and leaves the volume to others between them. No version is given up for it, and without twice the room there is
no copy. It gets its entry after its data, so it needs no flush and no record: without the entry there is no version. Power loss during the edit itself can
find the file partly changed and the copy missing, as today. Chains of swap files (`pinned_swap`, `unwritten`) are never handed over.

There are no deltas: every later change of a file would have to complete all older versions, and one mistake there would damage them without a trace. Large
files that programs change inside are nearly all databases and disks, which are left out anyway.

Many programs save as: rename `a` to `a~`, create `a`, delete `a~`. For 15 seconds the volume remembers that `a` became `a~`. The history stays with `a~`. Only
if `a~` is deleted in that time and there is a new `a` **of the same owner**, the old chain becomes a version of `a`, which takes the history over. A flush
makes sure that the new `a` is on the medium before `a~` goes; without versions both can be missing after a loss of power. If the power fails in between, both names have the history; the record tells the next mount to take it from `a~`. Any other deletion is final.

## Space

`free_clusters` stays the real number and decides about allocation. `free_clusters_shared` and `fs_stats` report it **plus all
clusters that can be reclaimed**, so every layer shows versions as free space. They count for no folder and no user.

- `alloc_cluster`, `alloc_clusters` and `truncate_open_file_to` ask `ensure_free(n)` before they look at `free_clusters`, and a write asks for all it needs at once, so one that cannot fit costs no version. It runs under the volume lock that the caller holds, takes no other lock of the VFS and
  never allocates itself (the store drops a version rather than reclaim for it).
- It removes the oldest versions first, beginning with the user whose versions take the most, so nobody can push out those of others. It works in batches of what is missing, at least 256 MiB but no more than 1024 versions beyond the need, then one `make_room`, and looks at the real number again until it is enough or nothing is left. Clusters are given out only
  after the medium has forgotten the entry. Only then `NoSpace`.
- A background step keeps 3 % (64 MiB to 4 GiB) really free, so a writer rarely waits for that flush. When it has removed versions, it flushes the drive in the same second, not with the regular flush every 5 s. So a volume with less than this reserve left keeps no versions at all.
- A removed version leaves the reclaimable number before `free_when_forgotten` adds it to `free_clusters`. `make_room` itself removes no versions.
- Not reclaimable and not reported as free: update copies, and versions that are open.

## What is kept

One version per edit: none if the newest is younger than 60 seconds. Then all for an hour, one per hour for a day, one per day for 30
days. At most 100 per file, 50,000 per user and 100,000 per volume, since all are in memory: a new one takes the place of the oldest of the same file or user, and without one there is no new version. At most 10 % of the volume in total, files up to 1 GiB. Scope: system volume, below `/Users`. Left out: names that
start with a dot or `~`, `Library`, `AppData`, `node_modules`, `target`; temporary, log, database and virtual disk
files by extension; everything in a `protected::scope`; files with several names; swap; files that another system has not written to their end, because a version would show what was on the disk before. The clock can be wrong: each hour
at most 1/64 of all versions (or 16) goes by age, none for an hour after a jump, and none while the newest version is from the future. Values: `kernel/versions/*` in confd, set by `init`, on by default. Version 2 of that manifest turns them on where version 1 had stored them as off; whoever turns them off after that, in Settings under General, keeps them off. `settingsctl file-versions off` does the same. Then there are no new versions; those that exist can still be read, and go by age or when space is needed. The VFS decides by
path and passes the answer down, the file system knows no paths of users.

## Rights

Every call names the **file**, never a version. It passes the same checks as opening that file now: reading to list and open, writing to
restore and delete. LIST leaves out versions that the caller may not read. So later changes of its rights count. Reading a version needs **its own** stored rights as well: a private file that was
emptied and then shared does not show what it had before. After a change of the owner
(`chown`, `give`, `adopt`) older versions keep their rights: the new owner gets only what these allow. Restoring reads the version through OPEN, so its own rights count there as well, and then
renames through the VFS with all checks. It keeps the present owner and mode, and never brings setuid back. Only the owner and root can do it: with another owner the history would end.
The rename checks history, owner and mode of the file again. A file above the limit of `shm` that somebody has open is `Busy`.
An open version has no path for programs, and nobody can change its rights or write to it. A file that replaces one of **another owner** does not take over the history;
it is deleted. Otherwise the new owner could read old contents of somebody else. Update copies are for root only.

## Interface

One system call, `SYS_FILE_VERSIONS(op, a, b, c)` (752); Rust: `anyos_std::fs::versions`. Errors as for files; a version that is gone is `NotFound`.

| Op | Arguments | Result |
| --- | --- | --- |
| 1 LIST | path, buffer, bytes | Number of versions, newest first. Records of 32 bytes: `id u64, size u64, modified u64, saved u64` (Unix seconds) |
| 2 OPEN | path, pointer to id | Descriptor, read only. The version is not reclaimed while it is open. Programs that need a path get a copy in the private temporary folder |
| 3 RESTORE | path, path of the new file | Renames a complete copy, which the library has made from OPEN, over the file. The present content always becomes a version, otherwise the call fails and nothing changes |
| 4 DELETE | path, pointer to id (0: all) | |
| 5 SETTINGS | pointer, bytes | Unrestricted native root. `enabled u32, merge_seconds u32, largest_file u64` |
| 6 USAGE | path on the volume, pointer | `reclaimable u64, fixed u64, versions u64` in bytes, bytes, number |
| 7 KEEP | path, group, index | Unrestricted native root. Move this file into the update copy. Repeating it is fine |
| 8 PUT_BACK | path, group, index | The same. Move it back over `path`, atomically. `NotFound` if the copy does not have it, so also when it is repeated |
| 9 DROP | path on the volume, group | The same. Remove the copy. Repeating it is fine |

Update copies are `/.anyos-versions/u/GGGGGGGG/IIIIIIII`. The journal of `libupdate` knows which path has which index and which files were
new. `publish` calls KEEP where it deletes `.au-old` today; the confirmed start calls DROP; recovery calls PUT_BACK. All
three can be repeated by the journal. KEEP and PUT_BACK are one rename each, and on the medium when they return. After an interruption KEEP has to be repeated before DROP:
until then a file can have both names (#2445), and DROP would release its clusters. Groups belong to the volume of `path`, so the offline update uses the same calls below its mount point. A group stays over restarts
until DROP. Its state and the list of new files are a durable file of `libupdate`. The update checks the space for the new files before it begins. The kernel on
the boot volume (FAT) keeps its own backup.

## Parts and tests

`index.rs` histories in memory, `store.rs` entries, `pending.rs` records, `hand_over.rs` queue, `recent.rs` recent names, `copy.rs` changes inside, `policy.rs` what to keep
(no kernel types, tested on the host), `thinning.rs` its rounds, `replaced.rs` open files, `reading.rs` open versions, `space.rs` reclaiming, `update.rs` groups. `tests/storage/exfat_versions.rs` runs the exFAT of the
kernel on the host, on a disk in memory with the passes of the sector cache and the cache of the drive. It loses power at any write and must find: old or new content, every version
of a change that arrived, no cluster with two owners, no used cluster marked free. The older power-failure tests of the kernel run there as well.
Speed: sequential write and many small files before and after, at most 3 % slower.
