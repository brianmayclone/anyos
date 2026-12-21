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
