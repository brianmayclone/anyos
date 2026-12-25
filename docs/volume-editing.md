# Disk Utility and fdisk

Disk Utility lists physical disks, partition sizes, free ranges and mount
points. Select a partition or an unallocated range to see applicable actions.
Choose **Resize** or **Create** and enter the final size in whole MiB.
**Preview** validates the request. **Apply** writes the change to disk.
**Cancel** discards it. **More** contains format, delete and MBR boot options.

Resize requires an inactive MBR data entry matching exFAT or NTFS, or
an unflagged GPT basic data entry with one of those filesystems. The editor
rejects conflicting signatures, EFI system partitions and recognizable
system directories on exFAT. Never rely on those checks to identify all
possible boot installations.
The app launches the same editor as the terminal and refreshes the inventory
on completion or when a device appears or disappears.

## Offline editing

Back up files first. Editing requires administrator access and **every**
volume on the target disk to be unmounted. Keep the disk connected and
do not run another editor, mount or use the disk during the operation.
Use a live system to edit a disk containing the running OS.

Example using a disposable secondary disk. Confirm the actual device in
the inventory before entering any command. The first command lists disks.
The remaining commands only preview changes. To perform one step append
`--apply` to that command. Check the resulting layout before the next step.

```text
fdisk -l
fdisk create sdb 1M 64M
fdisk format sdb1 exfat
fdisk resize sdb1 32M
fdisk resize sdb1 78M
fdisk mount sdb1
fdisk unmount sdb1
```

Bare sizes and offsets are 512-byte sectors. K, M and G denote binary
units. A resize takes an absolute final size. Growth uses free space directly
after the partition. Creation only allocates an extent. Formatting erases
the selected volume. The standalone mkfs tools still execute immediately.
`fdisk sdb` opens the interactive editor. Enter `h` for help, `w` to write the
one current preview or `q` to discard it.

## Supported layouts and limits

- Primary MBR and mirrored GPT on 512-byte sector disks from 2 MiB to 2 TiB.
  Blank media use MBR. GPT edits are restricted to ordinary basic data
  partitions. MBR type changes and boot flags use the existing MBR entry.
  Hybrid or extended layouts and protected system partitions are refused.
- exFAT with one FAT, 512-byte sectors, clusters up to 128 KiB and at most
  4,194,304 clusters. The editor checks both boot regions, directory sets,
  stream chains and the allocation bitmap. It can relocate file data and
  directories and grow the FAT. The scan budget covers 65,536 streams and
  16 MiB of directory and system file contents.
- Volumes in a format that anyOS does not know are listed as `Unknown`. They
  can be deleted or formatted after a warning. Mounting and resizing are refused
  and leave their data unchanged. This includes CoreFS from earlier versions.
- With the x86-64 NTFS helper installed, **Shrink…** uses NTFS-3G to
  relocate data on a clean offline NTFS volume. Fully shut down Windows
  first. BitLocker volumes and hibernated or dirty filesystems are
  ineligible. Enter the desired final partition size. Preview runs the
  filesystem operation against an in-memory copy of the sectors it changes.
  Apply rechecks the plan, writes the filesystem and updates the partition
  boundaries last. Windows can request a filesystem check on the next boot.
  Select the new unallocated range to create another partition.
- The editor stages up to 64 MiB of changed sectors, rechecks targets and
  verifies each write. It attempts to restore original sectors after a
  write failure. This in-memory recovery cannot protect against power loss,
  device removal, concurrent access or process termination. Formatting
  does not support rollback.

## Checking an exFAT volume

`fsck.exfat sda2` checks a volume and changes nothing. `fdisk -l` shows the
names. The check reads both boot regions, all directories, the cluster chains
of all files, the upcase table and the allocation bitmap. It reports damaged
entries, clusters that two files use, chains that are too short and clusters in
use that the bitmap marks as free. Clusters that belong to no file are a
warning: they waste space but endanger nothing. The exit status is 0 without
errors, 4 with errors and 1 if the volume could not be checked. `--json` prints
the result for programs. There is no repair.

A mounted volume can be checked too. Files that change meanwhile can appear as
errors, so the check is repeated up to two times until it finds none. Errors
that remain should be confirmed offline. The check
needs one bit of memory per cluster and the part of the FAT that is in use.

The code is `libvolume::exfat_check`. It works on any `Disk`, also on the host.

## Regression tests

The host tests use memory images and a private temporary file. The optional
exFAT case requires exfatprogs. The x86-64 guest tests use a snapshot of the
boot image and a newly created secondary image. They need KVM, sfdisk,
exfatprogs and the two-drive desktop fixture.

```sh
cargo test -p libvolume --target x86_64-unknown-linux-gnu -- --include-ignored
python3 tests/storage/volumes.py --gui
python3 tests/storage/volumes.py --gui --gpt
python3 tests/storage/fsck.py
```

`tests/storage/system_partition.py` starts a small kernel image with a second
partition and checks which one becomes the system. It covers drives of earlier
versions with a CoreFS partition.

The NTFS helper test uses ntfs-3g host tools. The Setup regression boots
the installer ISO with KVM and OVMF, uses a disposable GPT disk and
checks the recovered file and its neighboring partition after shrinking.

```sh
python3 tests/compat/ntfs_resize_bridge.py build/sysroot/System/libexec/ntfsresize-bridge
python3 tests/storage/ntfs_resize.py build/anyos.iso build/ntfs-resize-test
```
