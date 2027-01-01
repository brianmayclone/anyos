# anyOS without installation

The installer medium also starts a complete anyOS. Nothing is installed, and no
disk of the computer is touched before somebody opens it. The same ISO works on
a disc and on a USB stick, with UEFI and with an old BIOS.

| Entry of the start menu | What happens |
| --- | --- |
| Install anyOS | The installer. Starts by itself after ten seconds. |
| Try anyOS without installing | The desktop. Changes stay in memory until the computer is turned off. |
| anyOS with saved data | The desktop. Changes stay on a confirmed USB stick when space permits. Otherwise they stay in memory. |

**L** instead of Enter starts an entry with all messages on the serial port.

The user `live` signs in by itself and has no password, neither has `root`.
Everything can be changed, files of the system with `sudo`. The icon **Install anyOS**
on the desktop leads back to the installer after a restart.

## Where changes stay

Choose **anyOS with saved data** to keep changes on the removable USB
stick you booted from. On first use the kernel adds partition 2 (type
`DA`) if there are at least 256 MiB available after the ISO and the
remaining partition slots are empty. Another ISO can overwrite this data.

On optical media, internal drives and unconfirmed devices, changes stay
in memory and disappear at shutdown. The same applies if the stick has
no suitable space.

**Saving to a file is temporarily disabled.** The live system ignores
`anyos-live.img` even when you select saved data. Keep existing files.
The early boot reader cannot safely distinguish a current file from an
archive after an interrupted rename. The `livedata` command can still
prepare an image, but this release cannot use it to save changes.

## Limits

- Without saved data half of the free memory can be filled, at most 8 GiB. Then
  programs are told that the disk is full. 96 MiB always stay free for the rest.
- There is no swap file.
- The Linux environment is not included, the installer unpacks it. Drivers that
  Install-Preparation added to the medium are only used by the installer.
- A stick can be removed only after the computer is off, a disc cannot be
  ejected.

## Security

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

The store in the USB partition, in blocks of 4 KiB: a header (`ANYSTOR1`,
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
