# anyOS on ARM64: plan

Status: 27 December 2026, based on `main` at 6e3573fd0. This page belongs to the branch `arm64`.
Nothing for ARM64 goes to `main` before the [bar](#the-bar-what-056893-can-do) is reached and the owner of the project agrees.

Words used here: **measured** means counted or run for this plan. **From a source** means read elsewhere, with a link.
**Open** means nobody has checked it yet.

## Goal

anyOS runs on x86-64 as before and on ARM64, from the same sources.

| Layer | On x86-64 today | On ARM64 |
|---|---|---|
| LXE (Linux) | x86-64 native | ARM64 native |
| WXE (Windows) | x86 and x64 native | ARM64 native, x86 and x64 translated |
| MXE (macOS) | Intel native, ARM64 translated | ARM64 native, Intel translated later |
| AXE (Android) | x86-64 native, ARM64 translated | ARM64 native |

First devices: NVIDIA Spark (desktop and notebooks with the same chip), then notebooks with Snapdragon X. Raspberry Pi comes later.

## In short

1. The ARM64 kernel in the tree **does not build today**. It is an older start for one QEMU machine, not a port for real computers.
2. The kernel is less tied to x86 than it looks. The largest problem is not assembly but **1,821 conditions for the processor, spread over 163 shared files**. Many exclude code that would work on ARM64.
3. The largest risk is **memory ordering**: code that is right on x86 only by luck. QEMU on a PC does not show this. It needs real ARM64 hardware.
4. macOS programs need almost nothing that only Apple processors have. MXE gives them pages of 16 KiB on top of those of 4 KiB in the kernel. We test that early.
5. For Windows programs for x86 and x64, **FEX** is the best candidate. Writing our own translator would be a project as large as WXE.
6. Spark comes before Snapdragon, because Snapdragon notebooks do not describe their hardware well enough through ACPI.

## 1. What is there today

### Does it build?

Measured: no. `kernel-arm64` stops with 103 errors in the first round, and more will follow, because Rust does not check types before names are right.
Most errors have one cause: shared code calls modules that are left out on ARM64, for example `drivers::gpu` (13 errors), `vfs::shm`, `handles`, `storage::requests` and `usb`.

### What can be kept

| Part | Lines | Judgement |
|---|---|---|
| `kernel/asm/aarch64` | 787 | Exceptions, switching threads and starting processors: keep. `boot.S` is written for QEMU's memory map and needs a new entry for UEFI. |
| `kernel/src/arch/arm64` | 1,994 | GICv3, timer, PSCI: keep as a base. Addresses are fixed for QEMU. |
| `kernel/src/memory/virtual_mem_stub.rs` | 776 | Lacked most of today's functions. Replaced by `memory/virtual_mem_arm64/`. |
| `drivers/storage_arm64.rs`, `network_arm64.rs`, `audio_arm64.rs` | 547 | Second versions of shared code. They fell behind and cause a part of the errors. **Remove**, use the shared modules. |
| `kernel/src/drivers/arm` | 2,603 | A second VirtIO stack over MMIO. Replace by the shared PCI drivers. |
| `origin/features/arm64` | | Last common commit 1 March 2026. Its content is in `main` or outdated. Do not merge. |
| "ARM64 Port" in `docs/architecture.md` | | Says the port starts. That is no longer true. |

One defect found by reading: `detect_memory` and `detect_cpu_count` look for `/memory` and `/cpus` one level too high in the device tree.
They never find them. The kernel then always assumes 512 MiB and starts one processor.

### Where x86 is assumed

Measured in `kernel/src` and `drivers`, without `arch/` and `boot/` of the processors. The kernel has 743 files and 303,353 lines, `drivers` 72,860 lines.

| Assumption | Places | Files |
|---|---:|---:|
| Conditions for the processor (`target_arch`) | 1,821 | 163 |
| Direct use of `arch::x86` | 497 | 167 |
| Use of the common interface `arch::hal` (good) | 613 | 150 |
| Names of x86 registers in saved states | 616 | 34 |
| Inline assembly | 255 | 49 |
| Port input and output | 260 | 25 |
| Page table registers CR0 to CR4 | 117 | 27 |
| FS and GS base | 100 | 22 |
| 32-bit mode of the processor | 73 | 23 |
| Page size as a number or constant | 1,551 | 343 |
| Fixed addresses of the upper half | 22 | 11 |

Files with the most conditions: `syscall/windows/mod.rs` (131), `syscall/handlers/display.rs` (84), `fs/vfs/mod.rs` (69), `task/loader.rs` (60),
`task/scheduler/mod.rs` (56), `syscall/mod.rs` (55), `task/loader/windows.rs` (52), `memory/vma.rs` (51).

Outside the kernel:

| Part | State |
|---|---|
| Programs and libraries in Rust | 21 files in `libs`, 4 in `bin`, 2 in `apps` and 6 in `system` use x86 vector functions. They need a plain or NEON version. |
| WXE libraries in C | Measured: of 361 files that compile alone for x64, 297 compile unchanged as ARM64EC and 293 as ARM64. 91 files contain assembly. Assembly files: 2,462 lines. |
| MXE runtime | 14,326 lines of Rust, assembly in 8 files. The libraries already compile for ARM64. |
| LXE base, Mesa, LLVM, FFmpeg, drivers in C | The builds name x86-64 as target. The projects themselves support ARM64. |
| Boot loader for UEFI | 2,484 lines of Rust, target x86-64 only. |
| Installer, updates, packages, App Store | No notion of a processor type. Needs one before the first ARM64 image is given to anybody. |

## 2. Structure

### The line

Three rules decide where code goes:

1. **Shared code has no condition for a processor.** It calls `arch::hal` or a type from `arch`.
2. **Code of a processor lives in `arch/<name>`**, `boot/<name>` or `kernel/asm/<name>`, in files with the same names and the same functions on both sides.
3. **A driver depends on a bus, not on a processor.** A PCI driver works wherever there is PCI. Only drivers that need ports or chipset parts of a PC are left out on ARM64, once, where the module is declared.

| Topic | Shared | Per processor |
|---|---|---|
| Memory | Areas of a process, page cache, copy on write, swap | Form of the entries, walking and changing tables, clearing the TLB |
| Threads | Scheduler, waiting, priorities | Saved registers, switching, vector state, thread pointer |
| System calls | All handlers | Entry, order of the arguments |
| Interrupts | Table of handlers, MSI for drivers | APIC or GICv3 with ITS |
| Time | Clocks, timers | TSC and APIC or the generic timer |
| Tables of the firmware | ACPI with uACPI, PCI over ECAM | MADT, GTDT, IORT, PSCI |
| LXE | Handlers | Numbers and layouts of structures |
| WXE | Everything above `CONTEXT` | `CONTEXT`, unwinding, start of a thread |

The selection happens while building. There are no function pointers and no traits as objects on fast paths, so x86-64 pays nothing.

### Keeping merges from `main` easy

- Small commits per file. Moving code and changing code are separate commits.
- No renaming and no reformatting of shared files.
- New ARM64 code goes into new files. `main` cannot conflict with them.
- `main` is merged at least daily and before each stage, without rebasing. The number of conflicts is written down each time.
- Up to stage 3, a shared file is only cleaned when a stage needs it. There is no large rework of files that `main` changes every day.
- The check for new conditions stays on this branch. A new place that comes from `main` is an entry in the work list, not an error of `main`.

### How we prove that x86-64 stays the same

A change that only moves code or replaces a condition must give the **same machine code for x86-64**. We compare function by function, with a build that leaves out source locations. Otherwise every moved line changes the panic messages and hides real differences.
Where it differs, the commit says why, and speed is measured in alternating pairs. The test suites of `main` run on the branch as well.

```bash
scripts/arm64/build-kernel.sh x86-compare      # before the change
cp build/x86-compare/kernel.elf build/before.elf
scripts/arm64/build-kernel.sh x86-compare      # after it
scripts/arm64/compare-kernel.py build/before.elf build/x86-compare/kernel.elf
```

The comparison covers instructions, not the contents of constants and variables. `build-kernel.sh arm64` builds the ARM64 kernel.

## 3. What could tear us apart

| Risk | Why | How we notice | How we prevent it |
|---|---|---|---|
| **Memory ordering** | x86 keeps writes in order, ARM does not. The kernel has 1,256 relaxed atomic accesses, 662 volatile ones and 59 `static mut`. The 43 relaxed writes of flags were read: none needs a change on x86-64. Only the flag `READY` in `drivers/textcon.rs` announces other data; it gets release and acquire here. The 4 places with `compiler_fence`, which orders nothing on ARM, were read and are right (`drivers/storage/ahci/mod.rs` has a real fence beside it, `task/scheduler/accessors.rs` stays on one processor). | Not in QEMU on a PC. Stress tests on real ARM64 hardware, Miri for small parts. | Read all lock-free code once, by list. One set of barriers for drivers (`before device`, `after device`) instead of single fences. Errors that also matter on x86 are reported separately. |
| **Order the compiler chooses** | Port instructions and the switches for interrupts are marked `nomem`, so the compiler may move memory accesses across them. Seen in the x86-64 kernel (VMMDev), reported for `main`. The ARM64 versions have the same mark. | Reading the machine code. | Remove the mark on this branch for ARM64, take over the x86-64 correction from `main`. |
| **Caches and new code** | After writing code, ARM needs the data cache cleaned and the instruction cache cleared. x86 does it alone. Concerns the loader, page cache, translators, JavaScript. | QEMU hides it. On hardware: rare crashes with valid code. | Do it at one place: when a page becomes executable. Programs get the usual functions of each system. |
| **DMA** | Devices may not see the caches. | Damaged data on some devices only. | Allocate through one function that knows from ACPI whether the device is coherent. 266 places in 79 files deal with physical addresses. |
| **Changing page tables** | ARM demands to remove an entry and clear the TLB before writing a different one. | Rare faults on hardware. | Only the memory module writes entries. A check in the KUnit build rejects forbidden changes. |
| **Page size** | macOS uses 16 KiB, x86 programs and most Linux programs for ARM64 expect 4 KiB. | Programs that refuse to start. | Stay with 4 KiB, test macOS programs early, see [section 5](#5-macos-programs-without-translation). |
| **Two versions of the same code** | This already happened: the `*_arm64.rs` files fell behind and broke the build. | The build of the other processor fails. | Rules above. ARM64 is built after each merge. |
| **Speed on x86-64** | Additional layers. | Comparison of the machine code, measurements. | Selection while building. |
| **Time for building and testing** | Mesa, LLVM and all programs a second time. | Longer runs. | Kernel and base first. Large parts prebuilt per processor, as for x86-64 today. |
| **Saved states in programs** | Debuggers, crash reports, .NET, Java and browsers read registers in the layout of each system. | Crashes only after an error in the program. | Take layouts from public headers, test each with a program that faults on purpose. |
| **No 32-bit mode** | Cortex-X925 is [64-bit only](https://github.com/ARM-software/arm-trusted-firmware/blob/master/lib/cpus/aarch64/cortex_x925.S). 32-bit Android libraries and 32-bit Windows programs cannot run directly. | Clear message at start. | Windows: translator. Android: the translator we already use has a 32-bit ARM part. Later. |
| **Work beside a fast `main`** | The branch drifts away. | Conflicts per merge are counted. | Daily merges, small changes. |

## 4. Windows programs for x86 and x64

### Candidates

| | Licence | 32 bit | x64 | AVX2 | Windows interface | Memory order of x86 | Code that changes itself |
|---|---|---|---|---|---|---|---|
| [FEX](https://github.com/FEX-Emu/FEX) | MIT | yes | yes | yes, [newer releases add more](https://www.linuxcompatible.org/story/fex2612-adds-avxifma-and-vnni-support-to-arm-x86-emulator/) | yes, `wow64` and ARM64EC | on by default, can be narrowed per module | watches pages, on by default |
| [Box64](https://github.com/ptitSeb/box64) | MIT | yes, for Windows programs | yes | [yes, by default on ARM64](https://github.com/ptitSeb/box64/blob/main/docs/USAGE.md) | yes, `WowBox64` and an ARM64EC build | **off by default**, levels 1 to 4 | watches pages, exceptions per program |
| QEMU | GPL 2 | yes | yes | yes | no | yes | yes |
| Own translator | ours | to do | to do | to do | to do | to do | to do |

QEMU is out because the project takes no code that is only under the GPL. The parts that FEX and Box64 bring along need their own look at the licences.

**Proposal: FEX.** Order of memory is right by default. That matters for programs with many threads, like Visual Studio and .NET.
Wine on ARM64 uses it through [the same Windows interface](https://github.com/AndreRH/hangover) that WXE can offer. Box64 stays the second choice behind the same interface.

**An own translator, honestly:** we would control everything. But x86 has thousands of instructions with side effects, x87 with 80 bits, several generations of vector instructions,
exact faults and code that changes itself. The existing projects have worked on this for years with a stream of corrections for single programs.
For the opposite direction anyOS also uses an existing translator and has about 750 lines around it (`libs/liba64`). That worked well and is the model here.

The [Steam translation proposal](steam.md) separates the Windows and Linux paths and defines tests for each guest architecture.

### How translated programs call our libraries

Start by translating the AMD64 application and its AMD64 WXE DLLs
together. Keep calls, callbacks and unwinding in the guest ABI. Translate
PE32 applications with their own 32-bit DLLs next. At the WXE service
boundary, validate guest pointers and marshal structures explicitly.
Keep AMD64, i386 and ARM64 CONTEXT layouts, exception records, thread
startup and return paths separate. The kernel sees a native ARM64 task.
FEXCore and the guest state belong in user space behind `libs/libx86run`.

Evaluate [ARM64EC](https://learn.microsoft.com/windows/arm/arm64ec)
and combined ARM64X libraries later, after measuring the guest DLL path.
Test mixed calls, callbacks and exception dispatch before replacing any
translated library. See the [translator design](steam.md) for the LXE
adapter and the separate translation acceptance sequence.

### What it costs

- Order of memory: loads and stores need stronger instructions. On newer processors plain loads of this kind cost [about as much as normal ones](https://prismix.dev/news/1d4f76206f8b); stores and unaligned accesses cost more. Must be measured with our programs.
- Programs that write code while they run (.NET, Java, browsers) are translated twice. First starts will be slow, so translations should be kept on disk as `liba64` does.
- We compare with Microsoft's Prism on the same computer with the same programs. No promise before that.

### Limits

Kernel drivers of Windows are different files for ARM64, and x64 drivers are never translated, on Windows neither. Device programs that install a driver need an ARM64 version.

## 5. macOS programs without translation

Measured: 3,949 pieces of ARM64 code from the programs MXE was tested with (Shotcut, GIMP, darktable, Cura, calibre, VLC, Krita, Inkscape, Blender, MuseScore,
Audacity, KeePassXC, Firefox and others), 433 million instructions.

| Feature | Found | Meaning |
|---|---|---|
| Matrix instructions of Apple (AMX) | none (1 match, by its position data) | Only Apple's own Accelerate library uses them. MXE has its own. |
| arm64e, the Apple form with signed pointers | no file | Apple uses it for its system. Programs are plain arm64. |
| Signed pointers in plain arm64 | in 3 files | Standard ARM instructions. Spark and Snapdragon have them; must be the right key setup. |
| Direct system calls | 11 in 8 files | Everything else goes through `libSystem`, which MXE provides. |
| Counters, thread pointer, random numbers | in few files | Standard registers. The kernel allows or answers them. |
| Atomic instructions of ARMv8.1 | 553 files | Present on all target devices. |
| Load-acquire of ARMv8.3 (`LDAPR`) | 1,144 files | Same. Raspberry Pi 4 lacks both and could not run these programs. |

- **Memory order:** programs for Apple processors use the normal ARM order. The x86 order of Apple processors is only for Rosetta. Nothing to do.
- **Page size:** MXE reports 16 KiB to these programs and builds such pages from four of the kernel ([`pages.rs`](../../system/mxe/runtime/src/sys/pages.rs)), translated and natively. **That this is enough natively is an assumption.** Before anything is built on it, two or three such programs (a browser, one that generates code) run natively on the ARM64 test computer, whose Linux uses 4 KiB. A 16 KiB kernel would break Windows programs for x86 and most of the shared code (1,551 places). Mixed sizes per process are possible on ARM and stay a later option.
- **Register X18** belongs to the system on macOS and Windows and is free on Linux. Windows needs it as pointer to the thread block. The kernel must keep it in every thread. ARM64EC and native code of the host must not use it (`-ffixed-x18`).
- **Thread pointer:** macOS reads `TPIDRRO_EL0`, Linux `TPIDR_EL0`. Both fit in one process. Only the kernel can write the first, so it needs a call for it.
- **Different calling convention:** Apple passes unnamed arguments on the stack, Linux in registers. `runtime/src/arm64.rs` handles this today between two processors and becomes smaller.
- Not covered: programs from the App Store of Apple that are encrypted, and programs that bring kernel extensions. Neither works today.

So MXE on ARM64 becomes simpler than on x86-64: the translator goes away for these programs.

## 6. Starting and devices

### Way to start

UEFI with ACPI first. A device tree is a second source of the same facts, needed for Snapdragon and later Raspberry Pi. Both fill one description of the hardware, and no driver asks where it came from.

| | QEMU `virt` | NVIDIA Spark | Snapdragon X | Raspberry Pi 5 |
|---|---|---|---|---|
| Firmware | UEFI, ACPI or device tree | [UEFI and ACPI, used by Linux from the shelf (user reports)](https://forums.developer.nvidia.com/t/can-dgx-spark-work-with-non-dgx-os/379085) | UEFI, but [ACPI is not enough for Linux](https://wiki.debian.org/InstallingDebianOn/Qualcomm/Tips), device tree per model | device tree |
| Interrupts | GICv3 | GICv3 with ITS (open) | GICv3 with ITS (open) | GICv2 |
| Disk | NVMe, VirtIO | NVMe | NVMe | SD card |
| First picture | from UEFI | from UEFI | from UEFI | from the firmware |
| Virtual machines | possible | open | [reserved by the maker](https://github.com/TravMurav/slbounce), so not in anyOS | possible |
| Network | shared drivers | open per device; [parts needed changes in Linux](https://github.com/RageLtd/linux-dgx-spark) | Wi-Fi over a Qualcomm interface | own driver |

The notebooks sold as [RTX Spark](https://www.nvidia.com/en-us/products/rtx-spark/specifications/) have a chip that is [described as essentially the one of the DGX Spark](https://www.i-scoop.eu/rtx-spark-n1x-laptops/). Their built-in devices differ per maker and are open.

Snapdragon needs much more work per device: clocks, power, keyboard and touchpad sit behind parts only a device tree describes. Hence Spark first.

### Drivers

| Group | On ARM64 |
|---|---|
| NVMe, AHCI, xHCI and everything on USB, VirtIO, Intel and Realtek network cards, HD Audio | Independent in principle. Need PCI over ECAM, MSI over ITS, DMA through one function and the right barriers. |
| Drivers in C with the Linux layer (`rtw89`, `iwl_wifi`) | Independent. The build names x86. |
| NVIDIA | Our driver speaks to the firmware of the card. Whether the graphics part of Spark behaves like a card is open. First picture through UEFI. |
| PS/2, IDE, PIT, PIC, ports, SMBus of PCs, VMware, AMD and Intel graphics inside processors | Left out. |
| Original Windows drivers (`drivers/nt`) | ARM64 drivers are other files. The layer needs the ARM64 layouts; x64 drivers never work. |

## 7. Testing

| Question | QEMU on a PC | ARM64 computer, in Linux (for example WSL) | ARM64 computer, QEMU with the hypervisor of Windows | Start directly |
|---|---|---|---|---|
| Does the kernel start, do KUnit and system calls work? | yes, slow | yes | yes, fast | yes |
| Page tables, exceptions, several processors | yes | in QEMU | yes | yes |
| Memory order | **no** | **yes**: locks and queues as normal programs. QEMU without acceleration probably shows it too, since each processor of the guest runs on a real core (open) | yes | yes |
| Forgotten cache care | **no** | yes for programs | yes | yes |
| Translation of x86, comparison with Prism | right or wrong only | yes | yes | yes |
| macOS and Android code natively | right or wrong only | yes, the MXE host is a Linux program | yes | yes |
| Speed | **no** | programs yes | mostly | yes |
| Drivers of real devices, sleep, battery | no | no | no | **only here** |

Notes:

- [QEMU supports the hypervisor of Windows on ARM64](https://www.qemu.org/docs/master/system/whpx.html), documented from Windows 11 24H2. It runs anyOS at almost full speed without starting it on the hardware itself. The owner of the test computer has switched the Windows feature on. The guest tests use it through `scripts/arm64/whpx`, see [real-processor.md](real-processor.md).
- Virtual machines *inside* WSL are probably not accelerated on ARM64: WSL [turns this off there](https://github.com/microsoft/WSL/issues/40735), according to a report that quotes its source. To check on the device.
- [Miri](https://github.com/rust-lang/miri) can show many ordering errors on a PC, for small pieces of Rust.
- GitHub offers ARM64 computers for public projects. A run per push on this branch could build and test the parts that are normal programs.
- A direct start on somebody's computer happens only after an explicit yes for that one test, from a stick, without writing to its disk.

### The ARM64 test computer

A notebook with the Spark chip (20 cores) is available for building and testing in WSL 2. Reported by its session:

| | |
|---|---|
| System | WSL 2, Linux 6.18, Ubuntu 26.04.1, 4 KiB pages |
| Processors | 20, all reported as Cortex-X925, 64-bit only |
| Memory | 46 GB, 43 GB available |
| Instructions | `LSE`, `LRCPC`, `BF16`, `I8MM`, `SVE2`, signed pointers and others |
| Missing | `BTI` is not reported, so nothing may rely on it. No `/dev/kvm`. |
| Tools present | git, clang, lld, llvm-objcopy, cmake, ninja, python3, rustup with the nightly of this project and `rust-src` |
| Tools missing | `iasl`, `qemu-system-aarch64` |

A build of today's `main` stopped there with the same 103 kernel errors. Outside the kernel it also found `libs/libwifi/build.rs` (and by reading `libs/libhttps/build.rs`), which insist on x86-64, and six system programs that `anyelf` refuses.

It is somebody's daily computer. Rules: only inside WSL, nothing changed in Windows, bounded load, sources only through this branch.

Only QEMU has to be installed to run anyOS there (`qemu-system-arm qemu-efi-aarch64`), by the owner. Locks, the kernel and programs can be built and tested without it.
A second Ubuntu only for anyOS is not needed for this. `ccache`, `libssl-dev` and a toolchain for ARM64EC follow with FEX, if it is chosen.

## 8. Stages

Each stage ends with something that can be checked. x86-64 passes its tests at the end of each.

| # | Stage | Done when |
|---|---|---|
| 1 | **Kernel builds and starts again.** Shared modules instead of `*_arm64.rs`, memory and processors found instead of assumed. | The kernel from today's sources starts in QEMU, KUnit runs, x86-64 machine code is unchanged or each difference is explained. |
| 2 | **Clean line, where needed.** Only files that stage 3 needs lose their conditions, each with its comparison. The rest follows with the stage that needs it. | The files of stage 3 have no `arch::x86` left. A check on this branch lists new places from `main` as work. |
| 3 | **Start like a real computer.** Boot loader for ARM64, ACPI, PCI, GIC with ITS, NVMe, xHCI, several processors. | QEMU with UEFI starts from an NVMe disk to a login on the console. The list of lock-free code is read, stress tests ran on ARM64 hardware. |
| 4 | **Desktop.** All own programs and libraries for ARM64, network, sound, installer, updates and packages that know the processor. | Installation, first start, update and the tests of the desktop in QEMU. |
| 5 | **LXE and AXE native.** | Terminal, `apt` and a graphical program of the ARM64 base; an ARM64 app without translator. |
| 6 | **MXE native.** The test with 4 KiB pages comes before it. | The programs of the compatibility list that run today, without translator. |
| 7 | **WXE, first ARM64, then x64, then x86.** Translate guest DLLs first, FEX behind `libs/libx86run`. | An ARM64 program, then an x64 program, then a 32-bit program with threads. Later .NET, Office, Visual Studio. Comparison with Prism. |
| 8 | **NVIDIA Spark.** | Starts from a stick: picture, keyboard, disk, USB, network. Then graphics. |
| 9 | **Snapdragon X.** Device tree, first with one model. | Same as 8 for that model. |
| 10 | **The bar.** | All rows of the table below. Then the decision about `main`. |

Stages 5, 6 and 7 do not depend on each other. Stage 8 can begin after 3 if a device is available, since a console is enough for the first start.

### Left open on the way

- **Kernel stacks with addresses of their own.** On x86-64, `memory/stacks.rs` gives the memory of ended threads back. On ARM64 the stacks still lie in the heap, which keeps the room of former stacks. The same order as for page tables applies there: first make every processor forget the addresses, then use them again.
- **A flush in every disk driver.** The file system keeps its order over a loss of power only if `flush_disk_checked` really empties the cache of the drive. The VirtIO driver does. Every driver for real hardware (NVMe, UFS, SD) needs it too, and must report a flush that failed.
- **Size of the xHCI driver.** `tests/source_structure.py` allows 2100 lines for `drivers/usb/xhci.rs`, this branch has 2185. The file is being rebuilt on the main branch. Afterwards our parts move to `xhci/arm.rs`, and the list and the limit stay as they are.

## 9. Memory above 1 GiB (draft)

Not built yet. This is the plan to read before the rebuild.

### What is wrong today

- `boot.S` maps exactly 1 GiB of RAM from 0x4000_0000 on, and the frame allocator takes one piece without a gap from there.
- Started through firmware this piece ends at the first page that the firmware keeps. In QEMU with 512 MiB or 1 GiB only 88 MiB are left, and the desktop does not start.
- The physmap uses the mapping of `boot.S`. The next GiB of addresses there belongs to the devices, so it cannot simply grow.
- The counters of shared frames (`frame_refs.rs`) cover the same 1 GiB.
- On ARM64 one static arena of 16 GiB costs about 2.5 MiB of the kernel, used or not.

### Target

Every usable page of the firmware's memory map, with gaps and above 4 GiB, up to the 2 TiB that the physmap allows on x86-64 too. We take the way of x86-64 and add no second one: one arena per GiB, metadata in its own RAM, nothing for a GiB without RAM (`physical/backend/sections.rs`).

### Steps

After each commit the 512 MiB image of today still starts. Order of the commits: the physmap part of ARM64 moves (3), arenas for both (4), the list of ranges (1), the physmap (2), the limits (5).

1. **One description of RAM.** ARM64 passes a list of ranges instead of start and size. From firmware it is the E820 list, from a device tree all `memory` nodes minus `/memreserve/`, `reserved-memory`, the tree itself and the initial data. Only `arch/arm64/{boot,uefi}.rs`. Overlapping entries count once, and a reserved one wins.
2. **A physmap of its own.** At the start the kernel builds tables at `PHYSMAP_BASE`, the address of x86-64, with 1 GiB and 2 MiB blocks and 4 KiB pages at the edges. It maps only usable RAM as normal memory, never a gap or a device: a speculative read there may end in an SError. A block is used only if usable RAM fills it completely, and only for ranges that the firmware reports as normal write-back memory. The kernel image and the devices stay where `boot.S` puts them. The tables come from the first arena, which `boot.S` has mapped.
3. **Direct sums become calls.** Places that add 0xFFFF_0000_4000_0000 themselves use `physmap::ptr` or `phys_to_virt`: `drivers/arm/{input,gpu,blk,virtqueue}.rs`, `drivers/network/virtio_mmio.rs`, `task/dll.rs`, `virtual_mem_arm64/mapping.rs`. The way back from an address to a frame gets one function that knows image and physmap.
4. **Arenas.** `sections.rs` serves both processors. The only difference is the first arena, which holds the kernel and which stage one uses. It is constant 0 on x86-64. ARM64 finds it at the start from the address of the kernel, since RAM does not begin at 1 GiB everywhere. `buddy::MAX_MEMORY` becomes 1 GiB for both, and `frame_refs.rs` goes away.
5. **Limits go away.** `LIMIT` in `uefi.rs` remains only for the kernel, the hand-over pages and the first arena. ACPI tables and the framebuffer may lie anywhere below 2 TiB. ACPI tables and runtime ranges are not in the physmap. They get a mapping of their own, read-only.

### Shared files

| File | Change | x86-64 |
|---|---|---|
| `memory/physical.rs` | `init_arm64` takes ranges; `cfg` around `sections` goes away | same code expected |
| `memory/physical/backend/sections.rs` | takes ranges and the number of the first arena | constant 0, compared |
| `memory/buddy.rs` | one size of an arena | unchanged |
| `memory/physmap.rs` | ARM64 part moves to `physmap/arm64.rs` first, then changes | unchanged |

If machine code of x86-64 changes in more than line numbers, I report it before the push. `memory/numa.rs` stays: on ARM64 all RAM is one node until SRAT is read.

### Devices

- A device that only knows 32 address bits needs memory below 4 GiB. On `virt` RAM starts at 1 GiB, so 3 GiB are there. `FrameAllocPolicy::LowIdentity`, which means "any" on ARM64 today, really gives memory below 4 GiB, and fails if there is none. xHCI and USB rely on it. Each driver with such a limit is checked (HDA, USB 2, SD).
- NVMe, xHCI and VirtIO get 64-bit addresses. A test puts their buffers above 4 GiB on purpose, and one reads a USB disk with 6 GiB of RAM.

### Tests

- Host tests for the list: gaps, overlaps, partial pages, 1024 entries, entries out of order, wrap around.
- KUnit: write and read a page of every arena; share and split a page above 4 GiB; free frames before and after.
- Guest: 512 MiB, 1, 3, 4, 6 and 16 GiB through firmware and through the device tree, up to the sign-in, emulated and on the real processor. With 6 GiB one program fills more than 4 GiB and checks it.
- x86-64: comparison of the machine code, the full check as always, and a KUnit run on x86-64 after the second commit.

### Risks

- A wrong memory type on a gap shows only on real devices, not in QEMU. Hence only usable RAM is mapped.
- `boot.S` maps the first GiB as a whole, gaps included. After step 2 the kernel narrows this mapping to the image: first the entry becomes invalid, then the TLB forgets it, then the smaller entries come.
- Two mappings of the same frame must have the same memory type. Uncached buffers for devices must therefore not use pages that the physmap maps cached; to be checked before step 2.

## The bar: what 0.5.6893 can do

Commit 9b4e4d208. "None" means nothing works on ARM64 yet.

| Area | On x86-64 | ARM64 |
|---|---|---|
| Start | BIOS and UEFI; menu, normal and verbose | Kernel does not build (UEFI only planned) |
| Installation | From ISO and stick, with drivers added | none |
| Update | From the settings | none. The boot partition gets at least 128 MiB, so that several kernels fit. |
| Several processors, NUMA, sleep, power | yes | processors: old code, rest none |
| Memory | Swap, copy on write, large pages, shared files | none |
| Disks | NVMe, AHCI, SCSI, USB, SD, Intel VMD | none |
| File systems | exFAT, FAT, NTFS, ISO, SMB, overlay | shared code, untested |
| Desktop and own programs | Compositor, Finder, Settings, App Store, Surf, Studio, Mail and others | none |
| Graphics | VirtIO, AMD, NVIDIA, Intel; Vulkan and OpenGL | none |
| Network | Ethernet, Wi-Fi, IPv4 and IPv6, TLS, VPN | none |
| Sound, Bluetooth, USB devices, gamepads | yes | none |
| LXE (beta) | Base with `apt`, graphical programs | none |
| WXE (beta) | x64, x86, .NET, Office, games, installers | none |
| MXE (alpha) | Intel and Apple processors, DMG | none |
| AXE (alpha) | x86-64 and ARM64 apps | none |
| Virtual machines (AVM) | Intel and AMD | none, differs per device |
| Security | Rights per program, certificates, keyring, TPM | none |
| Tests | KUnit, `ci-tests.sh`, full regression, compatibility lists | none |

The detailed list of programs is `docs/app-compatibility.md`, that of devices `docs/driver-compatibility.json`.

## Decisions

For the owner of the project:

1. **FEX (MIT)** as translator for x86 programs, before stage 7. Work until then does not depend on it.
2. **Moving shared code on this branch** (stage 2), under the proof in section 2.
3. **On the ARM64 test computer:** installing QEMU in WSL. Later: QEMU with the hypervisor of Windows, and whether anyOS may start there directly.
4. **First Snapdragon model**, before stage 9.
5. Whether virtual machines (AVM) belong to the bar, since Snapdragon does not allow them.

Decided here for technical reasons, unless somebody objects:

- 4 KiB pages in the kernel, until the early test with macOS programs says otherwise.
- Processors from ARMv8.1 with atomic instructions. This includes Spark, Snapdragon X and Raspberry Pi 5, and excludes Raspberry Pi 4.
- UEFI and ACPI before the device tree.
- No 32-bit ARM programs at first.
