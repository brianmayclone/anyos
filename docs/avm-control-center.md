# Anywhere Virtual Machine

Open **AVM** in Applications on x86-64. The control center manages AVM
profiles for the current anyOS user. The older CoreVM application uses a
separate library. AVM is experimental. A successful hardware test verifies
the processor path. Installing a particular guest also requires firmware,
storage and virtual devices supported by that guest.
See the [AVM hardware and command-line guide](avm.md) for boot profiles,
the guest device model and the display protocol.

![The overview of a machine](avm/overview.png)

## First machine

Allow **Hardware virtualization** when AVM asks for it. Permissions can be
changed later in Settings under Apps. In a virtual anyOS installation the
outer hypervisor has to pass on AMD-V or VT-x. **Machine > Test hardware**
runs a short check.

1. Click **New machine…** and choose the system. The choice sets a suitable
   amount of memory, processors and disk space. **Another system** takes any
   x86-64 installer. **Linux kernel** starts a kernel file without an
   installation and is meant for developers.
2. Enter the installation medium, an `.iso` file. For Ubuntu Desktop and
   Windows Server 2022, **Download…** loads it from the manufacturer.
3. Click **Create**. The disk is a file that starts empty and grows as the
   machine stores data. **Existing file…** uses a disk you already have.
4. Click **Start** and install the system. Shut it down afterwards, click
   **Eject** and start again from the disk.

A machine can have 128 MB to 32 GB of memory and 1 to 16 processors. anyOS
needs additional memory for itself. **Settings…** changes a machine while it
is off: three disks, the installation medium and two network adapters.

## Installation downloads

![Loading an installer from the manufacturer](avm/download.png)

Choose a folder and a file name. The page shows the space that is needed and
free. Each file is larger than the free space of the development image, so
use a further exFAT volume such as `/Volumes/disk1`. AVM runs
`/System/bin/avmfetch` for the transfer and uses the file only after it has
been checked. **Cancel** removes what was loaded so far.

### Sources and interrupted transfers

The default Linux installer is [Ubuntu Desktop 26.04.1 LTS for AMD64](https://releases.ubuntu.com/26.04/).
The Windows preset uses [Windows Server 2022 Evaluation in German](https://www.microsoft.com/de-de/evalcenter/download-windows-server-2022).
For a different version or edition, choose your own ISO. The user must
choose **Download** to start a transfer. Neither image is bundled with anyOS.

The [shared catalog](../libs/libavm/src/media.rs) records file sizes and
SHA-256 digests. The Ubuntu digest comes from Canonical’s checksum list.
The Windows digest was measured on the ISO obtained from Microsoft.
The worker requests at most 4 MiB at a time and records progress on disk.
After a restart, select the same installer, folder and name. **Resume**
rechecks the saved prefix and requests the remaining bytes. The ISO is
published only after the combined digest matches. **Cancel** removes the
staging files. If a release moves on the publisher’s site, choose your own file
or update the entire catalog entry after checking the new release.

The same worker can run from a terminal. The last line is for resuming
an interrupted transfer in place of starting a fresh download.

```sh
avmfetch linux /Volumes/disk1/ubuntu.iso
avmfetch windows /Volumes/disk1/windows.iso
avmfetch linux --resume /Volumes/disk1/ubuntu.iso
```

## Data and console

The list on the left shows all machines. Select one with the mouse or the
arrow keys and press Enter to start it. **Remove…** takes a machine off the
list and keeps its files. Ctrl+N starts a new machine, Escape goes back.

While a machine runs, the title bar has buttons for the list of machines, a
gamepad, the text output, special keys, full screen and turning it off.
Alt+Enter leaves full screen. The machine keeps running while you look at
the list.

* The per-user ConfD entry `apps/avm/library` stores up to 32 machine
  profiles. Removing a machine keeps its files. Creating a disk writes
  the new file immediately even if setup is subsequently cancelled.
* Each new disk has its own `<name>.avm/Disk.avmdisk` file. It starts as
  a 512-byte AVMDISK1 header and grows with writes, up to the configured
  virtual capacity. It does not reserve that space. Use dedicated disk
  images and maintain free space on the backing volume. Existing
  `.avmdisk`, `.img` and `.raw` disks may be modified by the guest.
* One worker can run at a time in each window. The application sends
  `avm boot --config` a temporary UTF-8 snapshot. The display is shared
  memory owned by the application. Use the terminal and monitor icons in
  the title bar to switch between serial output and the guest screen.
  Direct Linux boot initially shows serial output. On the guest screen,
  open the keyboard menu and choose **Ctrl + Alt + Del** to send the
  key combination to the guest. The display preserves the guest aspect
  ratio and filters small text when shrinking the guest image to the
  physical display size. PS/2 mouse input is relative. The guest may
  apply its own pointer acceleration.
* Shut down the guest through its own operating system whenever possible.
  "Shut down" below the power icon asks the guest to do so. "Turn off"
  and the close button both ask before they turn off a
  running machine. This stops the worker and
  can interrupt disk writes. Escape dismisses the menu.

### Copy files into a running guest

Drop up to ten regular files onto the guest display while the virtual DVD
drive is free. AVM presents a temporary read-only disc. The disc, including
its directory data, must fit in 128 MiB. Choose distinct disc filenames.
Open the DVD inside the guest and copy the files to a writable folder.
Eject the disc before sending another batch.

The Alpine test read back a 1,760,016-byte document with the same SHA-256
digest and refused a second disc while the first was mounted. This is
one-way import. Dropping onto a guest folder does not select that folder
as the destination.

### Media checks and concurrent access

The manager checks configured media before starting a VM. If another
instance changes the library, reopen the manager before saving the
profile. The ATA backend requests an exclusive, nonblocking lock on a
writable disk image. A second writer must wait for the first instance
to close it. Failed startup also releases the lock. The sparse image
regression test writes above 4 GiB, reopens the disk and verifies the data.

[ATA tests](../bin/avm/src/vm/ide.rs) cover write caching
and flushes. [The file system tests](../kernel/src/fs/exfat/overwrite.rs)
check the bounds for overwrites within existing files. Set
`AVM_LOCK_TEST=1` when building the [fixtures](../tests/compat/avm/fixtures.sh)
and pass `--locks` to the [guest test](../tests/compat/avm/check.py) to
exercise competing opens.

## Reproducing the checks

Run the model tests from the project root without booting anyOS.

```sh
cargo test --locked --target x86_64-unknown-linux-gnu -p libavm -p avm --lib
rustc --edition 2021 --test tests/avm_manager.rs -o /tmp/avm-manager
/tmp/avm-manager
```

With a fresh UEFI image and nested virtualization available, run
`python3 tests/graphics/avm.py`. The test uses a disposable QEMU
snapshot. The optional `--media` flag needs the test images and serial
markers listed in the script. The optional `--download` flag enables
guest networking, creates a temporary sparse exFAT volume, starts the
Ubuntu download twice and verifies cleanup after both cancellations.

## Test coverage

| Installer | Downloaded bytes | Observed boot stage |
| --- | ---: | --- |
| Ubuntu Desktop 26.04.1 LTS | 6,482,409,472 | [GNOME live session](avm/ubuntu-desktop.png) with two vCPUs and a 32 GiB sparse disk |
| Windows Server 2022 Evaluation | 5,091,317,760 | [Desktop after ejecting the installer](#windows-server-from-virtual-disk) with one vCPU and a 64 GiB sparse disk |

Both transfers used the native worker and resumed in the anyOS terminal
after interruption. Each finished file was read back from its own exFAT
test volume. Both file systems passed `fsck.exfat -n`. The SHA-256 values
matched [Canonical's list](https://releases.ubuntu.com/26.04/SHA256SUMS)
and a separate copy of the Microsoft download respectively. The AVM
assistant then attached the local files from those volumes. In the Ubuntu
test, the kernel brought up both processors and detected the system disk
and DVD. After [graphical startup](avm/ubuntu-boot.png), the live system
mounted its compressed file systems and started systemd. The extended
run used a serial console selected in GRUB. Alt+F2 opened GNOME's
**Run a Command** dialog. A second run with unchanged boot options also
reached the graphical installer and accepted a switch to German. If the
login screen appears, select **Live session user** and press Enter.

Cold boots are still inconsistent. During repeated testing, Plymouth
sometimes failed while the boot continued. Other attempts stopped in
the guest kernel or failed to find the live medium. The register and
DVD interrupt fixes have separate tests. The cause of all boot failures
has yet to be established.

### Windows Server from virtual disk

The German Windows Server 2022 Standard Evaluation with Desktop Experience
(build 10.0.20348.587) completed setup in AVM on a nested AMD-V system.
The test used one vCPU, 2 GiB of RAM and a 64 GiB virtual disk.

1. Choose **Standard Evaluation with Desktop Experience** for a graphical
   desktop. Select the empty virtual disk and let Windows complete its
   automatic restarts. If prompted to boot from DVD again, let the prompt expire.
2. Finish the Administrator setup. Open AVM's keyboard menu and send
   **Ctrl + Alt + Del** to sign in.
3. Shut down from Windows. In AVM, click **Eject** and start the machine again.
   Sign in again to verify that the installation persists.
4. Use the guest keyboard menu for **Ctrl + Shift + Esc** (Task Manager)
   or **Super + R** (Run). Both shortcuts reached Windows in the disk-only test.

See the [guest app results](avm/everyday-apps.md) for individual tasks.
These checks cover an installed Windows guest. Applications launched
directly from Finder through WXE have [separate results](wxe/everyday-apps.md).

![Ubuntu Desktop language selection inside AVM](avm/ubuntu-setup.png)

The AMD-V guest ran under KVM with nested virtualization. A self-test executed
instructions, wrote memory, performed port I/O and halted. The test installer
then wrote an MBR and data to both sparse disks. Booting from disk read the
test data back, including a location beyond 2 GiB. The direct Linux path used
an Ubuntu x86-64 kernel with a small test initramfs and started two CPUs.
A full Ubuntu desktop installation, general USB passthrough and Intel
hardware remain unverified in this test series. Keep a backup of virtual disks before experimenting.

To reproduce the boot test, run `bash tests/compat/avm/fixtures.sh STAGE /path/to/vmlinuz`
with a new staging directory. Add that directory to the root of a disposable
anyOS image with mkimage. Run `python3 tests/compat/avm/check.py --linux --image IMAGE`.
The guest test requires nested virtualization, NASM, xorriso, cpio and a C
compiler with static library support.

For download tests, use a fresh anyOS image. The default checks a 4 KiB
range above the 4 GiB offset on each server. The restart test stops after
a durable checkpoint, reopens the volume, resumes the download and cancels.
Full tests consume several gigabytes each and leave the volume in their
output folder. The test verifies the exFAT metadata and hashes the ISO
independently after QEMU exits. Use separate, empty output folders.

```sh
python3 tests/storage/avm_media.py
python3 tests/storage/avm_media.py --restart
python3 tests/storage/avm_media.py --full linux --output build/check-ubuntu
python3 tests/storage/avm_media.py --full windows --output build/check-windows
```

The following offline tests reuse those two volumes on disposable snapshots.
The wizard creates a new boot profile with the default hardware. For Ubuntu,
the harness temporarily selects the serial console in GRUB and checks for
the live system reaching systemd without a kernel oops or lost interrupts.
With `--desktop` it boots the default Ubuntu entry unchanged, selects the
highlighted **Live session user** if prompted and waits up to ten minutes
for the graphical language selector. For Windows, it
checks the language selectors in the graphical installer. Neither test
installs to disk or accepts license terms.

```sh
python3 tests/graphics/avm_installers.py --linux build/check-ubuntu/data.img --output build/boot-ubuntu
python3 tests/graphics/avm_installers.py --linux build/check-ubuntu/data.img --desktop --output build/ubuntu-desktop
python3 tests/graphics/avm_installers.py --windows build/check-windows/data.img --output build/boot-windows
```

To exercise keyboard and mouse delivery, assemble the small test guest
with `nasm -f bin tests/graphics/avm_input.asm -o key.img`. Include
`/key.img` in the disposable test image, then run
`python3 tests/graphics/avm.py --input`. The test confirms the A key,
Tab and Shift+Tab followed by Space, left button press and release,
and the total PS/2 movement after a motion longer than a single packet
can encode. It switches to serial output and back, verifies that opening
the keyboard menu sends no key sequence and checks all eight PS/2 bytes
of Ctrl+Alt+Del after selection. With `--media`, the test also creates a fourth profile, pages
through the library, removes the temporary profile and presses Enter
again to check that the hidden confirmation cannot run twice.
