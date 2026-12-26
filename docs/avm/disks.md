# Virtual disks in AVM

Shut down the guest before changing its drives. In the AVM Control Center,
open the machine settings and advance to the hardware page.

- **System disk** holds the operating system. After installation, select
  **System disk** under **Start first from** to boot without the ISO.
- **Data disk 1** and **Data disk 2** each accept a separate disk image.
  Choose **New…** to create a growing AVM disk, or browse to an existing
  image. Save the settings before starting the guest.
- **×** detaches a disk from this profile. Its file stays on the host.

A new disk is blank. Check its size and serial number before partitioning it
in the guest. The guest can write to every attached disk. Keep backups and
leave room on the host for images to grow. Avoid using the same file for
multiple drives. AVM takes an exclusive lock when opening a writable image.

| Slot | IDE channel | Device | Serial suffix |
| --- | --- | --- | --- |
| System | Primary | Master | 000 |
| Data 1 | Primary | Slave | 001 |
| DVD | Secondary | Master | — |
| Data 2 | Secondary | Slave | 002 |

The slot determines the serial number. Moving a disk to another slot changes
its serial. Use a filesystem UUID for persistent mounts in Linux. The DVD
tray remains available with all three disks attached. Disk changes take
effect on the next launch. Hot-plugging writable disks is unsupported.

## Fast disks

**Fast disks and network for Linux** in the settings attaches the disks as virtio
disks instead of IDE, and also gives the machine the [fast network](network.md#fast-network). New Linux machines with a new disk use it from the start. For
an installed system it can be changed at any time if the system finds its disks
by UUID, as the usual installers set it up: `/dev/sda` becomes `/dev/vda`.
Windows has no driver for these disks and does not start from them. The DVD
drive stays on IDE. The disks sit in the PCI slots 8 to 10 and keep the serial
numbers of the table above. Both firmwares can start from them.

The device is `bin/avm/src/vm/virtio/disk.rs`. It checks every address, length
and sector number of the guest, and the host tests send broken requests on
purpose. A guest that does not ask for flushes gets every write in the file
before it is reported as done.

Measured on 26 December 2026 with Alpine 3.25 and `dd` past the cache of the
guest, anyOS itself in a virtual machine on a busy computer, so the values
vary a lot:

| Access | IDE | Virtio |
| --- | --- | --- |
| Blocks of 1 MiB | 56 to 133 MB/s | 168 to 460 MB/s |
| Blocks of 4 KiB, one after another | 4.4 to 5.0 MB/s | 12.6 to 13.6 MB/s |

The row with 1 MiB was measured before the disks had interrupt messages.
300 MiB of random data had the same SHA-256 digest after a restart. Debian
13.8, installed on IDE with UEFI, started from the fast disk without changes.
Not tested: installing onto a fast disk, a second and third fast disk, and
Intel processors.

## Verification

With both data slots populated, Windows Server 2022 reported a 64 GiB
system disk and two online data disks of 4 and 8 GiB via `Get-Disk`.
The guest initialized the blank images as GPT disks, created NTFS volumes
and wrote distinct marker files. After a Windows restart AVM had recreated
the VM, reopened the images and booted the system disk. Both markers were
readable with their original contents.

Debian 13 reported a 32 GiB system disk, both data disks and the optical
drive via `lsblk`. Independent test writes to the two empty data images
returned distinct contents after guest shutdown, closing AVM Control Center,
reopening the saved profile and booting from disk. The host tests also cover
secondary-channel DMA, IRQ 15, switching between DVD and ATA, and reading
stored sectors after reopening images. A second emulated IDE controller
cannot claim either data disk while the first holds it. Failure to attach
a data disk releases the new startup's locks on the other images.
