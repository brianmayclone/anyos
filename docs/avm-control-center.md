# Anywhere Virtual Machine

Open **AVM** in Applications on x86-64. The control center manages AVM
profiles for the current anyOS user. The older CoreVM application uses a
separate library. AVM is experimental. A successful hardware test verifies
the processor path. Installing a particular guest also requires firmware,
storage and virtual devices supported by that guest.
See the [AVM hardware and command-line guide](avm.md) for boot profiles,
the guest device model and the display protocol.

![The new machine assistant in anyOS](avm/custom-iso.png)

## First launch

Allow **Hardware virtualization**. Hover over the processor in the title
bar to see the detected backend. Click it to run **Test hardware**. Return
with the arrow, Enter or Escape after the test. In a virtual anyOS
installation, the outer hypervisor needs to expose AMD-V or VT-x.
Permissions can be changed in Settings under Apps. Reopen AVM after changing
them.

1. Choose **Custom ISO** to browse for a local x86-64 installer, including
   another Linux distribution. This option needs no separate kernel file.
   **Ubuntu Desktop** and **Windows** offer downloads for Ubuntu Desktop LTS
   and the German Windows Server 2022 Evaluation. **Linux kernel** accepts
   a local x86-64 kernel image with optional initrd and kernel parameters.
2. On Hardware, choose RAM and the requested processor count. The profile
   carries 128, 256, 512, 1024, 2048 or 3072 MiB and 1 to 16 vCPUs. The Ubuntu
   Desktop preset starts with two vCPUs and Windows with one. Both start
   with 2048 MiB. The host needs additional memory for anyOS.
3. Choose **New** beside System disk for an installation target. Optionally
   attach a second disk. With **Custom ISO**, saving a selected ISO
   without a system disk opens the disk creation assistant. Select ISO first for an installer or live system.
   Leave the ISO field empty to start from a bootable disk.
4. Save the profile, then click its preview, name or play icon to start.
   After installation, shut down the guest, open the gear beside its name,
   eject the ISO and start from the system disk.
   Media changes take effect at the next boot.

## Installation downloads

![Selecting a virtual volume and ISO name for Ubuntu in anyOS](avm/installer.png)

Choose a destination folder and ISO filename. Each ISO exceeds the capacity
of the 4 GiB development system image. On this image use a larger exFAT
volume such as `/Volumes/disk1` for the ISO and allow extra room for
the growing virtual disk on its own backing volume. The displayed
space requirement includes a 16 MiB reserve. AVM calls
`/System/bin/avmfetch` asynchronously. It attaches the destination only
after the worker reports success and the file exists. Cancelling asks the
worker to remove the temporary data. An existing image remains separate
and can be attached with **Browse**.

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
staging files. If a release moves on the publisher’s site, use **Browse**
or update the entire catalog entry after checking the new release.

The same worker can run from a terminal. The last line is for resuming
an interrupted transfer in place of starting a fresh download.

```sh
avmfetch linux /Volumes/disk1/ubuntu.iso
avmfetch windows /Volumes/disk1/windows.iso
avmfetch linux --resume /Volumes/disk1/ubuntu.iso
```

## Data and console

![Three example profiles in the AVM library](avm/library.png)

AVM opens the assistant when the library is empty. To add another machine,
use **+** in the title bar or press **Ctrl+N** in the library. Press Escape
or use the back arrow to leave the picker. The library shows up to three
profiles at a time. Use the title bar arrows or Page Up and Page Down to
change pages. The gear beside a machine opens its settings, including
**Remove**. Click its preview, name or play icon to start it.

The [native title bar](libanyui/anyui-api.md#title-bar-actions) shows a
short description when you point to an icon. Drag the title to move the
window. Release an icon outside its bounds to cancel the click. The library
uses 96 fewer logical pixels vertically, setup uses 48 fewer and the console
uses 42 fewer while preserving its 822 × 451 guest viewport.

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
  The power icon and the close button both ask you to confirm **Turn off
  virtual machine** while a guest is running. This stops the worker and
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
3. Shut down from Windows. In AVM, choose **Eject ISO and start from disk**.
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
