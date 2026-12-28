# Anywhere Virtual Machine

AVM runs x86 guests inside anyOS. The `avm` process owns a machine and its
guest RAM. See the [control center guide](avm-control-center.md) for
desktop configuration. The command-line tool communicates with the
anyOS kernel through `libavm` and emulates devices in Rust.
The graphical front end launches this process with
a boot profile and exchanges frames and input without a second hypervisor.

## Requirements

Use an x86-64 anyOS build with hardware virtualization enabled in firmware.
When booting anyOS inside KVM, expose the host CPU and enable nested
virtualization. Check the actual guest with these commands in anyOS.

```sh
avm info
avm test
```

The test runs 16-bit guest instructions that add 21 and 21, write the result
to RAM and an I/O port, check CPUID and halt. `AVM TEST PASS` requires
the port value, RAM value, masked RDSEED bit and final halt to match. The hardware regression run uses AMD-V and
nested paging. Intel VT-x requires separate hardware validation.

If an Intel guest stops with `invalid-guest-state` and `hw=33`, the
processor rejected the guest CPU state on VM entry. The final
`unsupported device or CPU state` message alone does not identify the
failing field. Check the kernel serial log for `VMX: invalid guest`, which
records RIP, CR0/CR3/CR4, EFER, entry controls and segment state. Include
the Windows or Linux version, whether anyOS runs on hardware or inside a
VM, and whether the failure occurs before firmware output or during OS
boot when reporting it.

## Boot profiles

```sh
avm boot --config "/VMs/Test machine.vm"
```

Each UTF-8 line contains one key and one value separated by the first
equals sign. Paths can contain spaces. Leave the values unquoted. Empty
lines and lines starting with `#` are ignored. Duplicate or unknown keys
are rejected. An example installer profile follows.

```ini
memory=2048
cpus=1
boot=iso
iso=/Images/Installer.iso
disk=/VMs/System.avmdisk
disk2=/VMs/Data.avmdisk
```

| Key | Meaning |
| --- | --- |
| `memory` | 128 to 32768 MiB of guest RAM, default 256. A Linux kernel without firmware gets at most 3072 MiB. Allow additional memory for the desktop, hypervisor and video. |
| `uefi` | File with the settings of the UEFI firmware. The machine then starts with UEFI instead of a BIOS. AVM creates the file at the first start. |
| `secure` | `yes` gives a new machine with UEFI the public keys of Microsoft, so that only signed systems start. See `third_party/ovmf/README.md` for the limits. |
| `tpm` | File of the security chip (TPM 2.0). Needs `uefi`. AVM creates the file at the first start. It holds the secrets of the chip in the clear, see `docs/libtpm.md`. |
| `graphics` | `virtio` gives the machine a virtio graphics card, default `vga`. It is also a VGA card, so firmware and systems without a driver keep their picture. |
| `acceleration` | `yes` offers the guest Vulkan, default `no`. Needs `graphics=virtio`. See [3D](avm/graphics.md). |
| `cpus` | 1 to 16 virtual processors, default 1. Start with one for an untested OS. |
| `boot` | `disk` by default, or `iso` for the first boot from optical media. |
| `iso` | Read-only El Torito installation image for the virtual ATAPI drive. Use a legacy BIOS compatible ISO. |
| `disk` and `disk2` | Writable system and optional data images. Use private files and keep a backup. |
| `disks` | `virtio` attaches the hard disks as virtio disks, default `ide`. Linux has the driver, Windows does not. See [disks](avm/disks.md#fast-disks). |
| `network` | `virtio` gives the machine virtio network cards, default `intel`. Linux has the driver, Windows does not. See [networking](avm/network.md#fast-network). |
| `clipboard` | `yes` lets a program in the guest share copied text with anyOS, default `no`. See [sharing](avm/sharing.md). |
| `kernel` | A Linux bzImage. Specifying this selects direct boot and bypasses firmware. |
| `initrd` and `append` | Optional initramfs and extra kernel arguments for direct boot. |
| `display_shm` | Optional video buffer allocated by the graphical front end. |
| `debug` | Where GDB connects: the path of a socket in the Linux environment, or a port that only this computer reaches. |
| `debug_wait` | `yes` keeps the machine stopped until GDB is there. |
| `clock` | `local` sets the clock of the machine to the time of day, which Windows expects. The default `utc` suits all other systems. |
| `driver` | A driver module that an anyOS guest starts with the system, see below. |

The virtual PC has SeaBIOS, a VGA option ROM, a PIIX IDE controller, two
ATA disks, an ATAPI DVD, ACPI power control, PS/2 input and a serial port.
Use a raw disk image or a dynamically growing AVMDISK1 image created by the
graphical front end. Keep the two disks distinct and never share a writable
image between running machines. The guest can repartition an entire image.

PIIX3 offers bus-master DMA for LBA28 hard disks. The guest supplies
a physical region descriptor table for each transfer. The controller checks
the descriptors before writing. The ATAPI DVD continues to use PIO.
An Alpine guest reported multiword DMA mode 2. A 16 MiB file retained its
SHA-256 digest after cache eviction and after a reboot.

The ATA controller also supports single-sector PIO and READ/WRITE MULTIPLE.
Each drive accepts a block size of up to 16 sectors. In the 128 KiB
controller test this reduces data interrupts from 256 to 16. The test
counts interrupts only. Guest flush requests synchronize the backing
file, and a reset discards only the unfinished transfer block.

New parts of an AVMDISK1 image collect in memory and reach the file in
pieces of 1 MiB. The table that refers to them follows after the data, when
the guest asks for a flush or after 64 MiB. If AVM or the computer stops
before that, the guest finds its disk as after its last flush. The image
still opens, and the unused parts are used again.

Installer resets through the chipset, fast reset port or i8042 close the
disks, tear down the current VM and start a fresh one. When a system disk
exists, the next boot prefers that disk while the ISO stays attached. Set
`boot=disk` and remove the `iso` line for future launches from disk alone.
A reset only changes the current session. A guest ACPI power-off ends the
session and releases the VM. The byte `0xfb` on the standard input presses the
power button of the machine. The guest receives it as an ACPI event and
decides itself what to do. Most systems shut down, some ask the user first.

The virtual I/O APIC uses the guest's physical or logical destination for
each device interrupt. An edge can be queued in a parked CPU's local APIC
until that CPU is ready to accept it. The ATA disk and ATAPI DVD have
independent interrupt lines. For legacy PIC operation the boot CPU still
receives unmasked device interrupts. The platform exposes a 24-bit ACPI
power management timer to calibrate the guest clock.

Linux reads the time without leaving the guest: AVM offers the clock of KVM
(`bin/avm/src/vm/clock.rs`), a page in guest memory with the speed of the
processor's counter. AVM measures that speed when a machine starts. In a test
it was about 80 millionths away from the value that the host had found.

## Debugging the guest

With `debug` in the profile, GDB controls the whole machine, including the
kernel, drivers and firmware in it. The virtual processors are its threads.

```sh
lxe run --user /usr/bin/gdb anyos_kernel.elf -ex "target remote /home/lxe-0/machine"
```

- Breakpoints replace an instruction in guest memory. If the address is not
  mapped yet, the breakpoint waits for it. With `debug_wait=yes` you can
  therefore stop at the first line of a kernel. On Intel processors AVM only
  notices the new mapping at the next exit of the guest and may be too late
  for the first instructions.
- While one processor steps, the others stand still and no interrupts arrive.
- After GDB detaches or the connection breaks, the machine continues. `kill`
  switches it off. Breakpoints survive a reset of the guest.
- Watchpoints use single steps and are slow. There are no hardware
  breakpoints.
- With `debug=/home/lxe-0/machine`, GDB in the Linux environment connects to a
  socket. Start it from the same terminal as AVM: only programs of the same
  user that come from there are let in.
- With `debug=7000`, AVM waits at 127.0.0.1. Only programs of the same user on
  this computer reach it, and no other computer does. Linux programs that root
  started are another user here and need the socket.

### Testing a driver

`avm driver FILE.mod` starts a small anyOS with the kernel of this system and
the driver in it. This computer never loads the driver. The output of the
driver appears in the terminal, and Enter unloads it. The test then reports
what the driver did not release. After a crash it prints the registers. The
complete kernel log is next to the driver, in `FILE.log`. The exit code is 0 if
the driver was started and unloaded without errors.

After a crash it writes the call stack and the addresses of the driver's
sections, which `addr2line -j SECTION` turns into source lines.

With `--test`, a Linux program uses the driver, for example through its file
below `/dev`. For `demo.mod` it is `demo-test`, a static program in the same
folder. It starts when the driver runs. When it ends, the driver is unloaded
and the test is over. The exit code is only 0 if that of the program is 0, too.
This also works with a debugger or a recording. `--test=NAME,NAME` passes these
names to the program as its arguments. The template of anyOS Studio runs only the
tests with these names.

GDB sees the test program as a library, so one session debugs both. The kernel
of the test system tells `avm` where the page tables of the program are. Below
the kernel, breakpoints only go into the memory of this program. A step over a
system call does not enter the kernel, but breakpoints there still stop. When an
instruction of the program fails, the kernel lets it try once more, so that GDB
stops before it. The program has to be linked statically to a fixed address.

`avm driver FILE.mod SOCKET` waits for GDB at a socket of the Linux environment.
GDB learns where the driver is before its first instruction runs. When kernel
code fails, the machine stops at the faulty instruction. The names of the
kernel's functions are in `kernel.sym`, next to the driver.

When the kernel or a driver crashes and no debugger is there, `avm driver` and
`avm kernel` keep the state in `NAME.crash` next to the log: the registers, all
memory that is not empty and the places of the drivers. `avm crash FILE.crash
SOCKET` shows it to GDB as a machine that has just failed. It cannot continue
or be changed. The registers are those of the processor that failed. Those for
floating-point numbers are not kept. The file contains whatever was in the
memory of the test machine. `bin/avm/src/vm/dump.rs` describes the format.

`avm driver FILE.mod - RECORDING` writes down what happens from the moment the
driver is loaded: every millisecond where the processor is and who has called
that, and every access to the training device, its interrupts and mistakes, and
the lines of the driver. The guest does not notice, but its processor has to
leave more often. The format is that of `profiler`, with two more kinds of
blocks that `bin/avm/src/vm/record.rs` describes. `avm kernel DISK.img -
RECORDING` does the same for a kernel from its start, without a training device.

The machine contains a training device to learn and test with, PCI card
`1234:11e8`. It has the registers of QEMU's `edu` device, so the same driver
also runs there: it computes factorials, raises interrupts and copies memory.
`bin/avm/src/vm/training.rs` lists the registers. Differences to QEMU: it only
sends interrupt messages (MSI), and it explains mistakes in the terminal, such
as a transfer without bus mastering or to an address that is no memory. Other
hardware of the computer is not passed to the machine.

### Testing a kernel

`avm kernel DISK.img` starts a disk with an anyOS kernel in a machine with one
processor and 512 MB of memory. The terminal shows everything that the kernel
writes, and `DISK.log` keeps it. Enter switches the machine off. If the kernel
crashes or restarts the machine, the test ends with an error.

`--cpus=4` gives the machine four processors, up to 16 are possible. They take
turns on one processor of the computer: the order in which they reach shared
data changes, but two never run at the same instant. In GDB each processor is a
thread; thread 1 is processor 0.

`avm kernel DISK.img SOCKET` waits for GDB at a socket of the Linux environment.
The machine stops where the kernel fails, also while it starts. After that,
GDB can continue, and the kernel prints its report.

Tested on AMD-V with an anyOS guest and two processors: breakpoints with and
without conditions, steps across emulated devices, and early boot. The VT-x
part has not run on hardware yet.

## Direct Linux boot

```sh
avm linux --kernel /vmlinuz --initrd /initrd --memory 256
```

This command uses one vCPU, serial console and an optional read-only
`--disk`. Put `--append` last. The default kernel arguments target a
self-contained initramfs with `/init`, the legacy PIC and a TSC clock.
ACPI, PCI and XSAVE are disabled on this diagnostic path. Use a profile to
test SMP. Linux gets an Intel MP table and individual local APICs.

```ini
memory=256
cpus=2
kernel=/vmlinuz
initrd=/initrd
```

## Front end protocol

The front end maps a shared region of at least `16 + 1920*1080*4` bytes.
The first four little-endian 32-bit words contain the sequence, width,
height and the attached gamepad. Bit 31 of the width says that the frame
contains the pointer of the guest, so the front end hides its own. A tightly packed ARGB8888 frame follows.
The producer sets the sequence to an odd value while writing and publishes
an even value with a release store. Readers acquire the counter before and
after a bounded copy, accepting only matching even nonzero values.

The child receives a byte stream on standard input. `ff` followed by a
set-1 scancode supplies keyboard input. `fe`, button mask, signed delta X
and signed delta Y encode relative mouse movement. `fa`, width and height
with 16 bits each ask the guest to draw in this size. An unframed `03`
stops the VM. Remaining input goes to COM1. Output contains guest console
data and diagnostic messages. Guest output never controls shared memory.

## Reproducing the hardware regression

The host needs QEMU with KVM and OVMF, NASM, xorriso, Python 3 and a built
anyOS UEFI image. The optional Linux stage also needs a trusted x86-64
bzImage, a static C toolchain, cpio and gzip. Use a fresh staging directory
and a private copy of the image. Never stage test disks over existing VM
images.

```sh
run=$(mktemp -d)
tests/compat/avm/fixtures.sh "$run/files" /path/to/vmlinuz
cp --reflink=auto --sparse=always build/anyos-uefi.img "$run/test.img"
build/buildsystem/mkimage --uefi --bootloader build/bootx64.efi \
  --kernel build/kernel/x86_64-anyos/release/anyos_kernel.elf \
  --output "$run/test.img" --image-size 4096 --sysroot "$run/files"
python3 tests/compat/avm/check.py --image "$run/test.img" \
  --output "$run/logs" --linux >"$run/test.log" 2>&1
cat "$run/test.log"
```

Match the image size to the source build. Omit the bzImage argument and
`--linux` together for the firmware-only run. The harness boots an offline
QEMU snapshot. All AVM commands execute in anyOS. The test CD writes a
boot sector to a disposable system disk and a marker above 2 GiB on a second
disk. It requests a chipset reset and verifies both disks after reboot. A
second independent AVM launch repeats the read. The Linux stage requires
both a message from PID 1 and confirmation that two processors started.

## Validation scope

Nested AMD-V tests reached a Linux initramfs, the Ubuntu live desktop
and an installed [Windows Server 2022 desktop](avm-control-center.md#windows-server-from-virtual-disk).
The first Windows installation stopped during restart with bug check
0x109. A fresh installation after the PIIX3 and local APIC changes
completed setup, shut down and booted from the disk without the ISO.
The rerun did not isolate the cause of the earlier crash. Long-running
workloads and Intel hosts still need validation, see the
[open points](avm/open-points.md).

## Processors

On AMD processors every virtual processor runs on a thread of its own, so a
guest with four of them does four times the work. One lock protects the devices
of the machine. A thread gives it up while its processor executes the guest or
sleeps. News for another processor, such as an interrupt, ends its run at once
(`AVMIO_KICK`) or wakes its thread. The code is in `bin/avm/src/vm/crew.rs`.

The processors take turns on one thread instead:

- on Intel processors, where this has not been tested. `avm` asks for the
  extension `AVM_EXT_KICK`, which the kernel reports only for AMD-V.
- with a debugger, for driver tests and for `avm kernel`. The order of accesses
  is easier to follow there.

Measured on 26 December 2026 with Linux 7.3 as the guest and four processors.
anyOS itself ran in a virtual machine on a busy computer, so only the
comparison counts:

| | Taking turns | At the same time |
|---|---:|---:|
| Computing on all four, compared with one | 1.0 times | 3.8 to 3.9 times |
| One processor wakes another and waits for its answer | 113 to 134 µs | 100 to 145 µs |
| Moving a page that three others read | 3.8 to 4.0 ms | 0.4 to 0.6 ms |

`avm test` checks that such news arrive.

Not tested yet: a computer on which anyOS runs without another virtual machine
around it, and taking memory away from a guest while several of its processors
run. `avm` itself never does the latter, Linux programs that use `/dev/kvm` can.

## Graphics

Windows guests have a standard VGA card with a linear framebuffer. All other
systems get the virtio card, which the front end selects through
`graphics=virtio`. It is a VGA card as well: firmware, boot menus and systems
without a driver use the old registers and see no difference. Linux has a
driver, and with it

- the desktop takes the size of the window, also after a change and in full
  screen, at most 1920 x 1080 pixels,
- AVM learns which parts changed, instead of searching the video memory,
- the pointer has the shape that the guest chose, and only one is visible.

The size is counted in the pixels of the anyOS desktop before scaling, so
text in the guest is as large as elsewhere on a display with 200 %.

The device is `bin/avm/src/vm/virtio/gpu.rs`, on top of the registers in
`virtio.rs` and the queues in `virtio/queue.rs`, which follow the virtio 1.2
specification. Everything a guest sends is untrusted: addresses, sizes and the
number of pictures are checked before use, and all pictures together may take
256 MiB. The host tests send broken values on purpose.

Tested with Fedora 45 (UEFI, GNOME) and Alpine 3.25 (BIOS, text console).

Programs in a Linux guest can also draw with Vulkan, see [3D](avm/graphics.md).

## USB devices of the computer

A machine can have a USB device for itself, for example a drive, after you
agree. See [USB devices](avm/usb.md).

## Interrupt messages

The virtio devices support MSI-X. A driver that uses it, as Linux does, gets
an interrupt of its own for each queue and no longer shares a line with the USB
controllers. AVM sends the messages only while the guest allows them, and
ignores addresses outside of the interrupt controller.

## Limits

The machine cannot have PCI devices of the computer, such as a graphics card.
[3D acceleration](avm/graphics.md) covers Vulkan in Linux guests, and only some
[USB devices](avm/usb.md) can be handed over. There are no snapshots, so keep a
copy of a disk image that matters. What is still open stands in the
[list of open points](avm/open-points.md).
