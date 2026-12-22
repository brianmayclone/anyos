# Windows kernel drivers

Status: plan. No Windows driver runs on anyOS yet. Progress is tracked in
[#2034](https://github.com/brianmayclone/anyos/issues/2034).

anyOS starts with its own drivers. Once the system volume is mounted it may
replace a basic driver, or fill a gap, with a Windows driver package the user
has installed. The Windows driver serves the normal anyOS disk, network,
audio and input layers. Native programs, LXE, WXE and AVM use it without
knowing about it.

## What real drivers ask for

Imports of the 14 amd64 drivers for Windows 11 in virtio-win 0.1.302:

| Driver | Kernel and HAL | Class library |
| --- | --- | --- |
| viostor (disk) | 6 | storport 11 |
| vioscsi (disk) | 5 | storport 17 |
| netkvm (network) | 31 | ndis 73 |
| vioinput, vioser, balloon and others (KMDF) | 10 to 36 | wdfldr 5 |
| viogpudo (display only) | 57 | tables passed at run time |
| All 14 together | 120 | |

These counts describe small, clean drivers. Vendor drivers need more, and
import counts leave out functions reached through tables, such as the KMDF
function table and the display interface. The functions can be added step by
step, driver by driver.

## Decision: run drivers in the kernel, on their own threads

| Option | Result |
| --- | --- |
| Inside the anyOS kernel | Chosen. Direct device access and speed. A driver fault can still damage the kernel, as on Windows. |
| In a user process | Drivers use privileged instructions and shared kernel addresses. Each would need emulation. |
| In a small virtual machine | Good isolation, but it needs VT-x or AMD-V, an active IOMMU for real protection, and a second interrupt path. Possible later with the same function set. |

Rules that follow from the choice:

- Functions use the Windows x64 calling convention. A function that is
  missing makes the load fail with its name. It is never a silent stub.
- Interrupt handlers, DPCs and driver threads run on dedicated threads that
  save the floating point state. Drivers use SSE registers freely.
- The per-CPU area gets the fields drivers read through GS, such as the
  current thread at `0x188`. A shared data page appears at
  `0xFFFFF78000000000`.
- IRQL maps to CR8, so that raising it really stops lower interrupts.
- An exception on a driver thread runs the driver's own handler tables. If
  none accepts it, the device is stopped, its bus mastering is switched off
  and the driver is marked as faulty. This helps with many crashes, not with
  memory a driver has already overwritten.

The code lives in `drivers/nt`, separate from the WXE user libraries. The PE
parser, relocation code, exception tables and registry format of WXE are
reused where they apply.

## Start order

1. The kernel boots with built-in drivers: firmware framebuffer, AHCI, NVMe,
   xHCI, HID, HD Audio and wired network.
2. The system volume is mounted.
3. The kernel reads the compiled driver store. It contains device IDs,
   services, registry values and file digests. INF files are parsed at
   installation, not at boot.
4. A Windows driver binds when the device has no driver, or when the user
   chose it over the built-in one. The built-in driver stops first and
   releases the device.
5. If start fails, the built-in driver takes the device back. After two
   failed or unfinished starts the package stays off until the user enables
   it. A boot menu entry skips all Windows drivers.

The disk that holds the system keeps its built-in driver until the boot
loader can load a package itself.

## Packages

- The user supplies the vendor package. anyOS does not ship or download
  Microsoft or vendor drivers without a license that allows it.
- Installation reads the INF, checks the catalog signature and digests, shows
  what the package binds to, and needs an administrator. A kernel driver has
  full control of the computer.
- Device Manager shows built-in and Windows drivers per device and lets the
  user switch or go back.

## Milestones

Each one ends with a driver binary that Windows also loads, unchanged.

| Step | Content | Proof |
| --- | --- | --- |
| 1 | Loader, imports, memory, spinlocks, threads, DPCs, interrupts, storport | `viostor.sys` reads and writes a second disk in a VM. Contents are compared from Linux. |
| 2 | NDIS 6 miniport | `netkvm.sys`, then the Intel driver for an emulated 82574L: DHCP, sustained load, unload |
| 3 | Driver store, INF, signature check, Device Manager, handover, recovery | Installation, restart, faulty driver, way back to the built-in driver |
| 4 | WDM device stack, Plug and Play, power, KMDF from the MIT licensed [Microsoft source](https://github.com/microsoft/Windows-Driver-Frameworks) | `vioinput.sys`, `vioser.sys`, then a USB driver |
| 5 | Wireless: WDI message interface, connected to anyOS Wi-Fi | The Windows driver of the RTL8922AE on the physical card |
| 6 | Audio, I2C, GPIO and sensors, by need of real notebooks | Physical devices |
| 7 | Display: WDDM | First a study, then display only with `viogpudo.sys` |

Step 7 is the largest by far. An accelerated graphics driver needs a
replacement for the Windows graphics kernel, video memory management and
scheduling, plus the vendor's user libraries in WXE. Native graphics drivers
continue in parallel and stay the way to acceleration for now.

## Limits

- 64-bit x86 only. No 32-bit and no ARM drivers.
- Drivers that hook into Windows internals, such as anti-cheat and antivirus
  filters, are out of scope.
- A driver that works on Windows 11 may still fail here. Support is recorded
  per driver and version in the [catalog](driver-compatibility.md).
