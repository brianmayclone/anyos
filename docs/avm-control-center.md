# Anywhere Virtual Machine

Open **AVM** in Applications on x86-64. The control center manages AVM
profiles for the current anyOS user. The older CoreVM application uses a
separate library. AVM is experimental. A successful hardware test verifies
the processor path. Installing a particular guest also requires firmware,
storage and virtual devices supported by that guest.

![The new machine assistant in anyOS](avm/assistant.png)

## First launch

Allow **Hardware virtualization** and choose **Test hardware**. In a virtual
anyOS installation, the outer hypervisor needs to expose AMD-V or VT-x.
Permissions can be changed in Settings under Apps. Reopen AVM after changing
them.

1. Choose **Linux** or **Windows** for installation media. Either browse for
   a local ISO or select the download button. Ubuntu Desktop LTS is the Linux
   download. The Windows download is the German Windows Server 2022
   Evaluation. **Linux kernel** accepts a local x86-64 kernel image and
   optional initrd and kernel parameters for direct boot.
2. On Hardware, choose RAM and the requested processor count. The profile
   carries 128, 256, 512, 1024 or 2048 MiB and 1 to 16 vCPUs. The worker and
   host determine which configurations run. Start with one vCPU.
3. Choose **New** beside System disk for an installation target. Optionally
   attach a second disk. Select ISO first for an installer or live system.
   Leave the ISO field empty to start from a bootable disk.
4. Save the profile, then choose **Start**. After installation shut the guest
   down, open **Settings**, eject the ISO and start from the system disk.
   Media changes take effect at the next boot.

## Installation downloads

![Selecting a virtual volume and ISO name for Ubuntu in anyOS](avm/installer.png)

Choose a destination folder and ISO filename. A second volume such as
`/Volumes/disk1` is useful when the system disk is too small. The displayed
space requirement includes a 16 MiB reserve. AVM calls
`/System/bin/avmfetch` asynchronously. It attaches the destination only
after the worker reports success and the file exists. Cancelling asks the
worker to remove the temporary data. An existing image remains separate
and can be attached with **Browse**.

## Data and console

![Three example profiles in the AVM library](avm/library.png)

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
  memory owned by the application. When a frame arrives, **Screen**
  and **Serial** switch between video with PS/2 input and the serial
  console. Direct Linux boot initially shows serial output.
* **Stop** requests worker shutdown over its input pipe and waits for exit.
  This can interrupt guest writes. Shut down the guest through its own
  operating system whenever possible.

## Reproducing the checks

Run the model tests from the project root without booting anyOS.

```sh
rustc --edition 2021 --test tests/avm_manager.rs -o /tmp/avm-manager
/tmp/avm-manager
```

With a fresh UEFI image and nested virtualization available, run
`python3 tests/graphics/avm.py`. The test uses a disposable QEMU
snapshot. The optional `--media` flag needs the test images and serial
markers listed in the script. The optional `--download` flag enables
guest networking, creates a temporary sparse exFAT volume, starts the
Ubuntu download twice and verifies cleanup after both cancellations.
