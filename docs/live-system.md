# anyOS without installation

The installer medium also starts a complete anyOS. Nothing is installed, and no
disk of the computer is touched before somebody opens it. The same ISO works on
a disc and on a USB stick, with UEFI and with an old BIOS.

| Entry of the start menu | What happens |
| --- | --- |
| Install anyOS | The installer. Starts by itself after ten seconds. |
| Try anyOS without installing | The desktop. Changes stay in memory until the computer is turned off. |
| anyOS with saved data | The desktop. Changes stay on the stick or in a file on a disk. |

**L** instead of Enter starts an entry with all messages on the serial port.

The user `live` signs in by itself and has no password, neither has `root`.
Everything can be changed, files of the system with `sudo`. The icon **Install anyOS**
on the desktop leads back to the installer after a restart.

## Where changes stay

Only **anyOS with saved data** keeps them. The kernel looks in this order:

1. **On the stick.** If the medium is a USB stick with at least 256 MiB after
   the ISO, the kernel uses that part the first time and adds partition 2 (type
   `DA`) for it. Other partitions are never changed: if there is one, the stick
   is left alone.
2. **In a file.** `anyos-live.img` in the main folder of an exFAT volume, on any
   disk that is connected. An installed anyOS makes one:

   ```
   sudo livedata create / 4G
   sudo livedata create /Volumes/disk1 512M
   ```

   The size can be 64 MiB to 32 GiB. Deleting the file forgets the changes.

If neither works, anyOS starts anyway, keeps the changes in memory, and the
desktop says so and why.

The saved data belongs to exactly one version of the medium, because it only
contains what differs from it. Another ISO starts with a new place on the stick:
writing an ISO to the stick removes the saved data. With the file, the desktop
says that it belongs to another version.

## Limits

- Without saved data half of the free memory can be filled, at most 8 GiB. Then
  programs are told that the disk is full. 96 MiB always stay free for the rest.
- There is no swap file.
- The Linux environment is not included, the installer unpacks it. Drivers that
  Install-Preparation added to the medium are only used by the installer.
- A stick can be removed only after the computer is off, a disc cannot be
  ejected.

## Security

- The file `anyos-live.img` counts only if it belongs to root and nobody else has
  rights on it. Otherwise another user of the computer could change the system
  that somebody starts later. `livedata` creates it that way and needs root.
- While the live system runs, the partition with its changes and the medium
  cannot be mounted, formatted or written by programs, not even as root.
- Disks of the computer are not mounted by themselves. Whoever sits at the
  computer can mount them, as with any other system on a stick. Only encryption
  protects data against that.
- The saved data is not encrypted.

## How it works

The root file system is an ordinary exFAT volume of 64 GiB on a disk that the
kernel makes up (`kernel/src/drivers/storage/live.rs`). Reads come from the
medium. A block of 4 KiB that is written goes to the store and is read from
there afterwards. So every program sees a normal disk, and no file system had to
learn anything.

`mkimage --iso-live FOLDER` writes that volume (`buildsystem/mkimage/src/live.c`).
Only the parts in use are on the medium: the start of the volume with the FAT,
and the clusters. Files in it are in one piece, so the ISO file system of the
installer refers to the same bytes, and everything is there only once.

`/live.map` on the ISO describes the volume, all numbers little endian:

| Offset | Size | Content |
| --- | --- | --- |
| 0 | 8 | `ANYLIVE1` |
| 8 | 4 | CRC-32 of everything from offset 12 to the end of the list |
| 12 | 16 | Number of this volume, made from its content |
| 28 | 4 | Size in blocks of 4 KiB |
| 32 | 4 | Clusters up to the last one in use |
| 36 | 4 | Number of parts, at most 64 |
| 40 | 12 each | First block in the volume, number of blocks, place on the medium in units of 2048 bytes |

The store in a partition or file, in blocks of 4 KiB: a header (`ANYSTOR1`,
checksum, number of the volume, sizes), a map with the block that each slot
contains, then the slots. The map goes to the disk with a flush, after the
content. After a loss of power the volume is as of the last flush, plus what was
overwritten in place since, like on a real disk.

The boot loaders pass `live` or `live=save` together with `iso_cd` or
`iso_disk`. `/System/live` tells programs that this is the live system,
`/tmp/.live-changes` contains what happens to changes: `memory`, `saved`, or why
saving does not work (`nowhere`, `foreign`, `small`, `damaged`, `disk`).

`config/live-users.conf` has the accounts, `config/live-boot.cfg` the menu for
computers without UEFI. The tests are `tests/compat/check_live_iso.py` for the
medium, `tests/compat/live_boot.py` for starts in virtual machines, and
`live_disk_keeps_changes` and `live_data_only_in_safe_places` in
`scripts/run-kunit.sh`.
