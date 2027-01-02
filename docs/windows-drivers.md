# Windows kernel drivers

Status: disk and Ethernet drivers work in a VM, with the unmodified
`viostor.sys`, `vioscsi.sys` and `netkvm.sys` from virtio-win 0.1.302 and
Intel's `e1i63x64.sys`. The Windows Wi-Fi driver of the RTL8922AE runs on the
physical card, and so does its Bluetooth driver. Settings finds, installs and
updates these drivers.
Progress is tracked in [#2034](https://github.com/brianmayclone/anyos/issues/2034).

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

### Relation to WXE

As on Windows there is a kernel side and a user side. `drivers/nt` offers the
kernel functions that drivers import. WXE offers the libraries and system calls
that programs import. A driver cannot call WXE libraries, and it starts before
any process exists, so it must not depend on them.

What both need has to exist once:

| Part | State |
| --- | --- |
| Reported Windows build | Same value, 19041 |
| Devices, disks, network, statistics | One anyOS layer. A Windows driver registers there like a built-in one. |
| PE parser | Two. The driver loader has its own small one. To be merged with the WXE loader in the kernel. |
| Registry | Two. Drivers read values from their package. Installed drivers have to appear under `HKLM\SYSTEM\CurrentControlSet` with step 3. |
| Device interfaces (SetupAPI, `DeviceIoControl`) | Missing. Needed for vendor control programs in WXE. |

## Start order

1. The kernel boots with built-in drivers: firmware framebuffer, AHCI, NVMe,
   xHCI, HID, HD Audio and wired network.
2. The system volume is mounted.
3. The kernel reads the driver store `/System/Drivers/nt`. Every folder is one
   package as the vendor delivers it. `libs/libinf` reads the INF file, finds
   the devices of this computer in it, and names the driver, its files and its
   settings.
4. A Windows driver starts by itself when the device has no driver. If the
   user chose it in Device Manager it also replaces the built-in one, which
   stops first and releases the device.
   Drivers of graphics cards start last, once all processors work
   (`start_cards`). They wait in loops for their own work items and interrupts.
5. If a driver fails, the built-in driver takes the device back. After two
   starts that did not reach a running system, one start leaves all Windows
   drivers out, so that the package can be removed. A start has succeeded after
   30 seconds, or earlier when somebody restarts or shuts down as usual.

A device that hangs does not hold up the system. Its driver works on another
processor than the input devices, resets the device after each failure and
tries again after 1, 10 and 60 seconds.

After login a message names every device that was set up for the first time.

The disk that holds the system keeps its built-in driver until the boot
loader can load a package itself.

## Packages

- The user supplies the vendor package. anyOS does not ship or download
  Microsoft or vendor drivers without a license that allows it.
- **Device Manager** searches a folder and everything below it for the
  selected device. It lists all fitting packages, the closest and newest
  first, copies the chosen one to the store and starts it. A device that has a
  driver changes over at once: the running driver stops, the device is reset
  and the new one starts. Only a driver that cannot stop keeps its device until
  the next start. The same button removes the package. A folder can serve
  several devices, for example one that anyOS Install Preparation added. It
  stays then, and a line `skip=VVVV:DDDD` in its `install.conf` keeps the
  package away from the device whose driver was removed.
  The question for an administrator comes when the button is pressed, and says so if
  the package has no valid signature. `sysupdate driver-add` gets the digest of
  the chosen files, copies them to a folder that only administrators can change, and
  checks and installs that copy. Files exchanged after the answer are refused.
  `sysupdate driver-remove` takes the package out again.
- **At the first sign-in** of an administrator, a card appears before the
  desktop when devices have no driver; after an installation it is a page of the
  introduction. It does not come back at later starts, however it ended. It searches, installs and starts drivers by itself and shows the state
  of each device. Within the introduction the next page follows by itself: 2.5 seconds
  after everything works, 5 seconds after any other result. Without a network the desktop comes after 8 seconds and the
  search follows when there is one. A device whose driver the user removed is
  left alone.
- **Settings, System updates** lists drivers next to releases of anyOS: for
  devices without one, and newer versions of installed packages. If a new driver
  does not run, the device gets its former one back.
- The globe button fetches the driver online. `sysupdate windows-driver` looks
  the device up in the Microsoft Update Catalog, downloads the archive from the
  update servers of Microsoft, checks its digest, unpacks it with `libs/libcab`
  and keeps it only if its signature is valid and its INF fits. The computer of
  the user gets the driver from Microsoft, anyOS does not hand it on. The
  search runs without rights and fills `.cache/drivers` in the folder of the
  user. Only `driver-add` needs an administrator. It compares the digest and
  installs a copy that nobody else can change. Verified
  with the RTL8922AE and an emulated 82574L, 82576, vmxnet3 and PVSCSI.
- The properties of a device show whether an anyOS driver or a Windows driver
  runs, and what became of the Windows package.
- Matching follows Windows: exact board IDs before general ones, sections for
  the reported Windows version before those for later ones. Sections for other
  processors and for servers are left out.
- `libs/libinf/src/signature.rs` checks the signature list (CAT) that the INF
  names. It accepts the certificates that Microsoft issues for tested and
  attested drivers and compares the hash of the INF and of every file that is
  installed. Device Manager shows the result. A package that differs from its
  signature is refused, one without a valid signature needs a decision after a
  warning. Dates and withdrawn certificates are not checked.
- The store lies in a system folder that only administrators can change.
- [Install-Preparation](install-preparation.md) adds packages to the installer
  before anyOS is on the computer. The INF and CAT file with the driver files in
  one folder below `/System/Drivers/nt` are enough, `driver.conf` is optional.

## Milestones

Each one ends with a driver binary that Windows also loads, unchanged.

| Step | Content | Proof |
| --- | --- | --- |
| 1 | Loader, imports, memory, spinlocks, threads, DPCs, interrupts, storport | `viostor.sys` reads and writes a second disk in a VM. Contents are compared from Linux. |
| 2 | NDIS 6 miniport | `netkvm.sys`, then the Intel driver for an emulated 82574L: DHCP, sustained load, unload |
| 3 | Driver store, INF, Device Manager, automatic start and messages, signature check (done); handover, recovery | Installation, restart, faulty driver, way back to the built-in driver |
| 4 | WDM device stack, Plug and Play, power, KMDF from the MIT licensed [Microsoft source](https://github.com/microsoft/Windows-Driver-Frameworks) | `vioinput.sys`, `vioser.sys`, then a USB driver |
| 5 | Wireless: WDI message interface, connected to anyOS Wi-Fi | The Windows driver of the RTL8922AE on the physical card |
| 6 | Audio, I2C, GPIO and sensors, by need of real notebooks | Physical devices |

Graphics cards use the drivers of their makers as well
([#3105](https://github.com/brianmayclone/anyos/issues/3105)). NVIDIA's
unmodified driver runs on a physical GeForce RTX 5090, and Windows and Linux programs
draw in 3D with it. See [Graphics packages](#graphics-packages) and
[Display drivers](#display-drivers).

## Disk drivers (step 1)

A package is a folder below `/System/Drivers/nt`:

```
# /System/Drivers/nt/viostor/driver.conf
service=viostor
image=viostor.sys
class=storport
match=1AF4:1001
match=1AF4:1042
```

Packages are read once at startup. A driver gets a device only when no
built-in driver names it. Each device has its own copy of the driver and its
own thread. That thread runs every routine of the driver in turn, so the
driver's locks are never contended. Finished disks appear like any other disk,
including automatic mounting of exFAT partitions.

What happens on a fault:

| Fault | Result |
| --- | --- |
| Function missing in anyOS | Not loaded. The log names the function. |
| Null pointer, invalid memory, division by zero, fast fail, `KeBugCheck` | The driver thread ends, device DMA is switched off, requests fail. The system continues. |
| Request without an answer | Disk disabled after 30 seconds |
| Write to valid memory of the kernel | Not detected |

Driver threads do not see the low memory that the kernel maps one to one, so a
null pointer faults instead of changing it.

Current limits: 512-byte sectors, up to eight requests at a time, one message
interrupt thread per adapter, no driver parameters, no unload, no power
management, and no exception handlers of C++ inside drivers. A wrong address in `memcpy_s`,
`memmove_s` or `RtlZeroMemory` stops the device even inside `__try`.

### Tests

- `tests/drivers/nt/build.sh` builds drivers that fail on purpose. It needs
  clang and lld. `tests/drivers/nt/image.rs` checks the loader with them, with
  60,000 damaged images, and with vendor drivers put into the same folder.
- In a VM, `viostor.sys` copied a 48 MiB file on an exFAT volume. SHA-256 and
  `fsck.exfat` on Linux confirmed the copies. `vioscsi.sys` found two disks on
  one adapter. Six failing drivers in the same boot were stopped or refused
  while the copy ran and the desktop kept working.

## Ethernet drivers (step 2)

`class=ndis` loads an NDIS 6 miniport driver. `replace=yes` lets a package take
a device from the built-in driver, which stops the device first. If the
Windows driver fails at any point, the built-in driver starts again. So far
the built-in virtio and Intel e1000 drivers can hand their device over.

```
# /System/Drivers/nt/netkvm/driver.conf
service=netkvm
image=netkvm.sys
class=ndis
replace=yes
match=1AF4:1000
match=1AF4:1041
# Optional values, whole numbers or text, that the driver reads from its
# registry key
value=*RSS:0
```

One thread initializes the adapter. A second one runs its interrupts, deferred
calls, sending and returned buffers. Threads that the driver starts share a
gate with them: only one of them is inside the driver, and it leaves the gate
while it waits. anyOS reports itself as NDIS 6.30. Drivers see one
processor. No offloads, no jumbo frames, no polling mode, and no suspend.
The network settings show the active driver as `Windows: <service>`.

In a VM `netkvm.sys` obtained DHCP and downloaded 64 MiB five times in a row at
about 30 MB/s. After a driver that crashes in DriverEntry, and after one that
registers no miniport, the built-in driver took over and the same download
completed.

Intel's `e1i63x64.sys` served the emulated 82574L in the same way: DHCP and
repeated 64 MiB downloads. It has not run on a physical card.

## Wi-Fi drivers on trial

A Wi-Fi driver can start and find networks but still join none. Without a
network there is no way to get another driver, so "it runs" is not enough.

- A new driver that replaces a working one stays on trial until there is a
  connection with an address. The former package waits in
  `/System/Drivers/nt.former`.
- A minute after the first attempt without success, the former package returns
  and starts without a restart, if the card can be reset. A message says so,
  and the version is marked in `nt.tried` for later versions of anyOS as well.
- A wrong password does not count. A saved one that has worked before, or the
  network that the former driver was connected to, does: answers that a driver
  loses look the same as a wrong password.
- Nothing is decided where no known network is in reach. The trial goes on
  after a restart.
- A package for exactly this card that an earlier anyOS installed beside one
  for several cards goes on trial once as well. If it fails, it is removed, and
  the card uses the other one. Where no other package is left, nothing changes.

`sysupdate wifi-trial` watches. `libs/libwindrivers/src/wifi_trial.rs` decides,
`libs/libdevices/src/wireless.rs` keeps the packages.

## Framework and Wi-Fi drivers

`class=wdf` loads drivers that are written against KMDF. So far they have to be
WiFiCx drivers. The Realtek RTL8922AE driver `rtwlane711.sys` runs unmodified
on the physical card, passed through to a VM:

- It loads its firmware, scans 2.4 and 5 GHz and connects with WPA2.
- DHCP, ping, and downloads of 20 MiB in 0.5 to 1.2 seconds
- Three connections in a row, each after a disconnect
- A downloaded archive passed its checksum. A copy with one changed bit failed.

| Layer | File | Content |
| --- | --- | --- |
| KMDF 1.x | `wdf.rs` | Objects, device start, interrupts, timers, work items, DMA buffers |
| NetAdapterCx 2.x, WiFiCx 1.x | `cx.rs` | Adapter, packet rings, settings, message requests |
| Native 802.11 miniports | `native.rs` | Messages of `wdi.rs` as older requests, packets with an 802.11 header |
| WDI miniports | `wdinic.rs` | Start sequence, messages as NDIS requests, packet path |
| Wi-Fi messages | `wdi.rs` | Scan, connect, keys, link to the anyOS Wi-Fi interface |
| C library, lists, time | `library.rs` | Tested on the host by `tests/drivers/nt/library.rs` |
| Files, timers, DMA, clocks | `system.rs` | Files only from the own package, read only |
| Firmware checks | `cng.rs` | SHA-1, SHA-2, AES |
| Registry keys, queues, properties | `wdfio.rs` | Settings of the package under every key |
| Trace | `trace.rs` | `trace=1` to `trace=5` in `driver.conf` shows what a driver reports to its developers |
| Calls | `calls.rs` | `trace=6` also writes every Windows function a driver calls to the serial log, with its arguments. This finds out why a driver does not start |

The driver associates and encrypts. anyOS runs the key handshake with
`wpa_core` and hands the keys to the driver. The driver reads files only from
its own package folder. If it fails, the built-in Wi-Fi driver takes the card.
A driver builds the security element of its association request itself. The
handshake repeats exactly that element if it stands for the same suites.

A driver calls the framework through function tables. An entry that anyOS lacks
stops the driver and logs the table and number. Vendor drivers use a fraction
of the entries. The counts come from pattern matching and are lower bounds:

| Driver | KMDF, of 458 | NetAdapterCx | WiFiCx |
| --- | --- | --- | --- |
| Realtek 8168 Ethernet `rt640x64.sys` (NDIS with KMDF 1.15) | 27 | | |
| Realtek RTL8922AE Wi-Fi `rtwlane711.sys` (KMDF 1.33) | 47 | 58 of 122 | 29 of 40 |
| Intel I225 Ethernet `e2fn.sys` (KMDF 1.31) | 55 | 67 of 124 | |
| Realtek Bluetooth filter `RtkBtFilter2.sys` (KMDF 1.15) | 107 | | |

Not implemented: WPA3 and protected management frames with WiFiCx, 6 GHz, roaming,
Wi-Fi Direct, access point, power saving, offloads, more than one transmit
queue, USB, unload, ECDSA signature checks for optional firmware files.

### Drivers of other makers

Without their hardware these drivers can only show that they load and start.
The test binds them to the `edu` device of QEMU. Each one ran its entry point
and stopped at the point where it looks for its own chip:

| Driver | Reached |
| --- | --- |
| Intel AX210 `NETwaw18.sys` (WiFiCx) | Firmware file read, then no hardware |
| MediaTek MT7925 `mtkwecx.sys` (WiFiCx) | Hardware preparation |
| Qualcomm WCN6855, WCN7850 `qcwlan64.sys` (WiFiCx) | Refuses the foreign device ID |
| Intel AX201 `NETwtw08.sys`, 7265 `NETwtw04.sys` (WDI) | Adapter opened, first register reads |
| Intel 8265 `NETwtw06.sys` (WDI) | Same point and same status as the 7265: set up completely, then no answer from the chip |
| MediaTek MT7921, MT7922 `mtkwl6ex.sys` (WDI) | Joins a WPA2 network with modelled cards, no hardware |
| Realtek 8723BE, 8822CE, 8852BE `rtwlane*.sys` (WDI) | Adapter not found |
| Qualcomm QCA6174 `Qcamain10x64.sys` (WDI) | Refuses the foreign device ID |
| Realtek 8168 `rt640x64.sys` (NDIS with KMDF) | Adapter not found |
| Intel I225 `e2fn.sys` (NetAdapterCx) | Hardware preparation |
| Broadcom BCM4360 `bcmwl63a.sys`, Atheros AR9485 `athw10x.sys` (NDIS) | Adapter initialization |

Ethernet drivers on NetAdapterCx have a data path that no hardware has tested.

No WDI card was available. `tests/drivers/nt/wdisim.c` is a WDI driver without
hardware that offers an open network and returns every frame. It checks call
order, messages and frame layout, and stops with a bug check on a violation.
Scan, connect, traffic and a second connection passed. It shows that both sides
fit together as anyOS understands the interface, not that a real card works.
Its network `wdisa2` allows only WPA3: the driver asks for the first frame of
the SAE exchange, checks the answer and reports a wrong password. This passed in
a VM twice, with a WPA2 attempt in between. A complete
exchange runs on the host only, in `libs/libwifi/tests/driver_sae.rs` and
against hostapd in `tests/wifi/hostapd`. anyOS offers WPA3 with a WDI driver
that announces SAE and protected management frames. In networks that offer WPA2
and WPA3 it still joins with WPA2, unlike the drivers of anyOS. A driver may turn on
protected management frames there by itself, as Intel's does; the handshake then
follows the security element of its association request. WiFiCx drivers join with
WPA2 for now.
It also checks the context that a timer object passes to its function: a wrong
offset there stopped Intel's `NETwtw10.sys` on a physical AX201 (8086:02F0)
shortly after it had started. With that corrected the driver ran on the card up
to the question about its capabilities, which it answers from data that
connecting the packet path creates. anyOS connects the path first since then,
and the test driver checks it. This order has not run on that card yet.

On a ThinkPad P15s Gen 1 the original driver of the Intel AX201 starts and finds
networks. The association succeeded, but no handshake frame arrived. The
driver starts with an empty receive filter and drops every data frame until
message 36 (`WDI_SET_RECEIVE_PACKET_FILTER`) sets one. It also drops
unencrypted frames unless message 28 exempts their type, with the bytes in the
order of the frame. anyOS sent no filter and swapped the type. It does both
right since then, and the test driver drops the same frames. In the next
attempt the first handshake frame arrived, and the card stopped with a hardware
failure (event 0xc000138a) on every answer. `NdisMAllocateNetBufferSGList` has
to list memory from the start of the descriptor, and the driver skips the room
in front of the frame itself. anyOS had left that room out, so the driver
skipped it twice and sent from a wrong address. The test driver checks the list
since then. Since version 0.4.4567 the notebook connects to a protected
network.

Microsoft publishes KMDF and
[NetAdapterCx](https://github.com/microsoft/Network-Adapter-Class-Extension)
under the MIT license, but building them needs headers of the Windows Driver
Kit, which are not free. anyOS therefore has its own implementation. The
sources and the kit's headers served as reference for behaviour, numbers and
layouts. No code or file from the kit is part of anyOS.

### Wireless drivers come in three models

The goal is every wireless driver, not one chip. The model follows from the
registration function and the class extensions that a driver names:

| Model | Found in |
| --- | --- |
| WDI (`NdisMRegisterWdiMiniportDriver`) | Intel 7265, AX201, AX210, BE200 (`NETwtw*`). MediaTek MT7921, MT7922. Qualcomm QCA6174, QCA9377. Realtek 8723BE, 8812AU, 8821CE, 8822CE, 8852BE. Broadcom BCM4352, BCM4360 (packages of 2015 and 2016) |
| WiFiCx on NetAdapterCx | Intel AX201, AX210, BE200 (`NETwaw*`). MediaTek MT7925. Qualcomm WCN6855, WCN7850. Realtek 8922AE |
| Older NDIS miniport without either, native 802.11 | Atheros AR9485. The newest package for Broadcom BCM4352, BCM4360 (2020) |

Where a maker has both kinds for a card, `image::before_wdi` makes the search
take the older kind last, even if it is newer by date. No Broadcom card has been
available to test this.

Drivers of network cards start once all processors work, as those of graphics
cards do. One that hangs in `DriverEntry` then keeps one processor and not the
whole start (`nativehang.sys` of `tests/drivers/nt/build.sh`).

`native.rs` runs native 802.11 drivers. It translates the messages of `wdi.rs`
into requests of that time (`OID_DOT11_*`) and its reports back. Packets travel as
with Ethernet drivers, with an 802.11 header. It offers WPA2 and open networks,
no WPA3 and no protected management frames. `tests/drivers/nt/nativesim.c` is such
a driver without hardware. It plays an access point with the whole WPA2 handshake,
compares the installed keys and stops with a bug check on a wrong structure. Scan,
an open network, WPA2, a wrong password and connecting again passed in a VM. No
real card has been tested.

This is a sample of packages from the Microsoft Update Catalog, not a complete
list. Only the RTL8922AE driver has been run on hardware. All of them also
import WDF.

anyOS therefore gets one Wi-Fi interface above the drivers and one adapter per
model below it. Scan, connect, keys and link state are the same for all.
WiFiCx passes the same kind of WDI messages as the WDI model, so their encoder
and decoder are shared. Nothing in these layers may depend on a chip or vendor.

Next: WDI and WiFiCx drivers on their own hardware, the older NDIS model, the Realtek 8168 and the Intel I225. Only the RTL8922AE is at hand
as a physical card. Other chips can be checked for loading, and need a computer
that has them for everything else.

## Drivers that ship with anyOS

The [catalog](driver-compatibility.md) lists for every driver whether it is an
anyOS or a Windows driver, its license, whether anyOS may hand it on, and
whether the image contains it.

The image contains three Windows packages, netkvm, viostor and vioscsi from
virtio-win under BSD-3-Clause. They set up virtio disks and network adapters of
virtual machines. Packages of Intel, Realtek, MediaTek, Qualcomm and Broadcom,
and the drivers that come with Windows, carry no license that allows this. They
only get onto a computer through its user.

Windows packages need a network connection or a USB stick to get onto a
computer. The basic drivers for usual notebook hardware therefore belong into
the image, network first. They come from anyOS itself or from sources whose
license fits, with firmware that may be redistributed.

Linux v6.12 has such drivers for every large maker of wireless chips:

| Driver | Chips | License |
| --- | --- | --- |
| rtw88, rtw89 | Realtek | GPL-2.0 or BSD-3-Clause |
| mt76 | MediaTek | ISC |
| ath9k, ath10k | Atheros, Qualcomm | ISC |
| ath11k, ath12k | Qualcomm | BSD-3-Clause-Clear |
| brcmfmac | Broadcom | ISC |
| iwlwifi | Intel | GPL-2.0 or BSD-3-Clause |

rtw89 already runs through `drivers/compat`. Many Ethernet drivers of Linux are
GPL only. For those chips anyOS keeps its own drivers. GPL only code and files
from Microsoft or vendors without such a license stay out.

## Graphics packages

A package of the class Display is stored, checked and then started in the running
system, without a restart and without a question. This holds for the cards of NVIDIA,
AMD and Intel and for those of virtual machines. A driver that does not work is reset,
and anyOS goes back to its standard display.

- The kernel gives the compositor a picture in memory, stops its own driver of
  the card and starts the new one. The desktop keeps its size if the driver
  offers it, and its windows in any case.
- If no picture comes within 30 seconds, six in a virtual machine, or the driver stops or hangs later,
  the driver of anyOS gets the card back and the desktop moves again. A message
  says so. If that driver shows nothing either, the screen stays dark and
  anyOS goes on: the power button turns it off without a menu. The computer never
  restarts by itself. The driver is noted as failed on the disk.
- A card that shows the picture of the firmware goes over in the same way, with 30
  seconds for the first picture. That picture stays as long as the driver has not
  started the card: if the driver does not load, nothing is reset and the former
  picture goes on. Later it cannot come back. So a driver that crashes or hangs gets
  one more start after a reset of the card, but not twice within a minute and at most
  five times in one start of the computer. If that fails too, the screen stays dark
  until the next start, and the driver is noted as failed.
- Switching off the driver of such a card, or removing its package, counts from the
  next start. `driverctl graphics-use off` ends with 3 then.
- Each change leaves the picture memory and the buffers of the virtio driver
  behind until the next start.
- While such a driver runs, the computer uses the lighter sleep: the screen is dark and
  programs stand still, but the devices keep their power, the card as well. The same holds
  for a screen that only shows the picture of the firmware.
- A driver that hangs with interrupts switched off cannot be ended: the timer
  does not reach its thread. Then only switching the computer off helps, and
  the driver does not start again.
- `/System/Drivers/nt.cards/bb-dd-f` remembers for the card in each slot the
  checksum of its driver, the answer of the user and what became of the driver
  (`libwindrivers::attempts`). The record is safely on the disk before the driver
  starts, else nothing starts. If the file cannot be read, the driver stays off
  until somebody switches it on in Device Manager.
- `attempts::rule` is the one place that says which cards start their driver:
  those of virtual machines and all of NVIDIA, AMD and Intel. The others only
  store one. The driver starts right after it was stored and checked. The kernel has the same list (`abi::may_start`) and ignores orders for
  other cards. `driverctl
  graphics-use on|off BB:DD.F` switches a driver on or off, as Device Manager does. Off holds for later versions too.
- A driver can report pictures while the monitor stays dark. So the first time
  that a version shows the desktop on a card, a window asks "Can you see this
  window?" (`Settings --graphics-seen`), also above the sign-in screen. Without a
  yes within 20 seconds the driver is noted as failed, open programs are asked to
  close and have 8 seconds, and the computer restarts once with the previous
  display. A yes is kept in `nt.cards/bb-dd-f.seen` for this card and this
  version (`libdevices::sight`). No button has the keys at first, so a password
  typed on a dark screen confirms nothing.
- The 20 seconds run only if somebody has used the computer in the last five
  minutes, here or over a remote desktop (`process::unused_ms`). Otherwise the
  window waits for the first input, and the computer does not restart.
- After such a restart a message names the driver, and the Display page of Settings
  offers to try it again.
- A driver has passed once it has drawn and answered for 30 seconds. If the
  computer stops before that, this version does not start by itself again. If it
  stops later without being switched off in order, the driver gets one more try.
  After ten minutes a crash does not count against it. If the computer is switched
  off in order during the first 30 seconds, the driver gets one more try too. A new
  version after a failure has its own try.
- The computer counts as switched off in order from the moment the shutdown begins
  (`/System/Drivers/nt.ended`). A driver that hangs after that is not noted.
- If the firmware does not say which card shows its picture, every card counts as
  that one, unless anyOS shows the desktop on another. The answer of the start
  holds, also if the picture changes its size.
- The order for the running system ends with `live`. The next start of the
  computer deletes one that a power cut left behind and starts nothing.
- The entries "Without the manufacturer's graphics driver" and "No graphics
  acceleration" in the start menu start without any of these drivers.
- At every start of anyOS `driverctl graphics-start` does the same once the
  desktop is there.
- Removing the package brings the desktop back at once, except on a card that showed
  the picture of the firmware.

A card without the desktop starts its driver in the background, also one with 3D.
Such a driver has to draw a picture and read it back first (`proof.rs`). A
thread stops a driver that hangs.

A driver stays stored if the card shows the desktop and

- anyOS draws with the card itself (VirGL), or
- it shows the picture of the firmware, there are more cards, and nobody knows which one
  that picture belongs to.

A driver that replaces a running Windows driver starts with the next start.

- The INF must fit the card, and a list signed by Microsoft must cover the INF
  and the driver. Packages without a valid signature are refused.
- Every file that the INF names is stored, also the libraries for programs.
  Each is checked against the list while it is copied. Files that the maker
  packed as `name.dl_` are unpacked first. 1 GiB of the disk stays free.
- Removal deletes the package and calls off a planned test.
- Install Preparation puts the same files into the installer, see
  [there](install-preparation.md#graphics-cards). anyOS starts the driver by itself
  then, also in the live system.
- System Update stores the package that Microsoft offers for the card, also at
  the first login and without a question. That is for cards without any driver.
  A card of NVIDIA or AMD that shows the picture of the firmware works already, so its
  driver comes only with a click on it (`display::on_request`).
  For GeForce RTX 50 and Radeon RX 9000 Microsoft had only packages for complete computers
  (January 2027), so a card that was bought alone gets no offer.
  If it fails, the screen may be dark, so the computer restarts with its standard display
  as soon as somebody is there (`sight::after_failure`). Intel's is not
  offered for such a card yet. It asks the catalog for the exact
  board first and reads there which boards a package serves, so nothing is
  loaded that does not fit. Archives up to 2 GiB are unpacked piece by piece.

`driverctl` does the same for a command line. It asks for an administrator and
takes only packages with a valid signature:

```
driverctl package-install 01:00.0 /path/driver.inf
driverctl package-try 01:00.0
driverctl package-cancel 01:00.0
driverctl package-remove 01:00.0
```

Device Manager gives the chosen package to `sysupdate driver-add`, like every
other driver. The digest covers all files that are stored. They are copied once,
to a folder that only administrators can change, and compared before they take
their place. It also opens `.inf` files and selects the device that fits. `package-try` writes `/System/Drivers/nt.display`, which asks
for one test at the next start. The line names the place, the device, the board
as `device:vendor`, the revision and the SHA-256 of the driver:

```
01:00.0 10de:2b85 4199:1458 a1 <sha256>
```

The kernel must delete the file before it loads the driver, so that a failed
start is not repeated.

Device Manager offers this test for every card whose driver anyOS starts
(`libdevices::display::testable`), and so does `driverctl package-try`.

`tests/drivers/nt/package.py` stores the unmodified package of viogpudo in a VM,
refuses changed, unsigned and incomplete ones, plans and calls off the test, and
removes the package. `tests/drivers/nt/live.py` moves the desktop of a VM to
viogpudo and back, also from a driver that hangs. A virtual card proves nothing
about a real one. `driver_add.py` takes the way of Device Manager,
and also gives a network card to `netkvm.sys` and back.

`wxe --prepare-system` runs at every start, and `wxe --refresh-graphics` when a
driver starts or stops later. While the kernel reports `running`
for the card, it writes what Windows programs look for: `Enum\PCI` with the
place of the card, the class key with the libraries that the INF names, and a
link to the package in `DriverStore\FileRepository`. `VulkanDriverName` is left
out: programs use the Vulkan driver through the graphics service only. Otherwise
they would find the card twice.
It also writes `/System/Drivers/nt.running` for programs of anyOS and the other
layers. The file is absent while no such driver runs:

```
card=01:00.0 10de:2b85
name=NVIDIA GeForce RTX 5090
version=32.0.16.2147
vulkan=/System/Drivers/nt/10de-2b85/nv-vk64.json
vulkan32=/System/Drivers/nt/10de-2b85/nv-vk32.json
```

Otherwise only the device is there, without a driver, so that a setup finds the
card and programs use the parts of anyOS.

A setup program for Windows calls `newdev.dll`, for example `DiInstallDriver`,
or the driver lists of `setupapi.dll`. If an administrator approved the setup,
the kernel starts `driverctl package-setup` with the INF. It checks the
signature of every file, stores its own copy for the card that fits and answers.
The setup gets no rights in the kernel, and the driver does not start by that.
Success means that the package is stored. A package without a valid signature
gets `TRUST_E_NOSIGNATURE`. For a program without approval, and for other kinds
of drivers, WXE opens the INF with Device Manager. The user decides there after
the call has returned, so it fails with `ERROR_CANCELLED` (1223).

`tests/drivers/nt/setup_handover.py` runs this in a VM with the unmodified
package of viogpudo: programs of both widths install it in both ways, a changed
one is refused, and after an order for one test the driver runs at the next
start and is in the registry. `tests/drivers/nt/windows_update.py` does the same
with the package that the VM loads from Microsoft itself.

Checked on the host with the unmodified packages NVIDIA 621.47 (RTX 5090),
Intel 31.0.101.2146 (8086:9b41) and AMD 32.0.21045.1000 (1002:744c of Dell): the INFs
match, and the signatures of INF and driver are valid. `tests/drivers/nt/needs.py` lists the kernel functions
that a driver imports and anyOS lacks, and those that only return a constant. With
`--table` it compares all drivers in a folder of unpacked packages.
It compares names and says nothing about behaviour.

## Limits

- PCI devices only. Windows drivers for USB devices need a USB interface in
  the driver framework first.
- `drivers/platform/pci_hotplug.rs` watches PCI Express slots with hot-plug
  support. A device that is plugged in gets its built-in network driver or its
  driver package. Bridges, such as those in docks, are not set up, and only one
  wired network adapter is in use at a time.
- 64-bit x86 only. No 32-bit, no ARM and no running graphics drivers yet.
- Drivers that hook into Windows internals, such as anti-cheat and antivirus
  filters, are out of scope.
- A driver that works on Windows 11 may still fail here. Support is recorded
  per driver and version in the [catalog](driver-compatibility.md).

## Bluetooth adapters on USB

Vendor drivers for Bluetooth are filters. In Windows they sit between the USB
bus and the Bluetooth driver of Microsoft, load the firmware and pass all
requests on. In anyOS

- `drivers/nt/usb.rs` is the bus below: it runs their transfers with the USB
  core of anyOS, and it sends them the requests of the anyOS Bluetooth stack in
  the format of Windows (URB). The order matters: descriptors, configuration,
  then several waiting requests for events. The Realtek driver starts to load
  its firmware when it sees the third one.
- `drivers/nt/wdfusb.rs` has the framework objects for that: requests, queues,
  collections, USB device, interfaces and pipes.
- `kernel/src/drivers/bluetooth/usb_transport.rs` goes through the driver if
  there is one. If the driver fails, it uses the adapter directly.

Verified with the unmodified Realtek driver 18.4032 and the physical RTL8922A
radio (13D3:3617), started without firmware: firmware loaded, adapter ready
after 3.5 seconds, search for devices runs to its end. Pairing through a driver
is not verified yet. The setup card at the first sign-in also found, installed and
started this driver by itself.

Drivers of the other vendors run against an emulated radio,
`tests/drivers/bt_radio.py`. All of them are unmodified and start with an empty
chip:

| Vendor | Driver | Emulated chip | Firmware sent | Ready after start |
|---|---|---|---:|---:|
| Intel | `ibtusb.sys` 24.80 (KMDF) | AX201, 8087:0026 | 801,424 bytes | 7.7 s |
| MediaTek | `mtkbtfilterx.sys` 1.1147 (WDM) | MT7961, 0E8D:7961 | 534,272 bytes | 4.0 s |
| MediaTek | `mtkbtfilterx.sys` 1.3.17 (WDM) | MT7961, 0E8D:7961 | 529,792 bytes | 1.4 s |
| Qualcomm | `BtFilter.sys` 10.0.0.1272 (WDM) | QCA6174, 0CF3:E360 | patch and settings | 1.0 s |
| Broadcom | `bcbtums.sys` 12.0.1.960 (WDM and KMDF) | BCM20702A1, 0B05:17CB | 33,845 bytes | 0.9 s |

The time counts from the start of the system. The emulation accepts any
firmware, so this is no proof for a physical chip of these vendors.

### Drivers of the older model (WDM)

`drivers/nt/wdm.rs` is the stack of device objects that these drivers expect.

- The driver puts its device on the one of the bus. Request packets walk down,
  completion routines run on the way up and can stop there.
- After `AddDevice` come the start of the device and the request to power up.
- The result of a selected configuration is delivered at passive level. The
  MediaTek driver reads registers of the chip and waits inside its completion
  routine; at a higher level it would skip the firmware.
- Registry keys show the settings of the package, including the ones in the
  hardware section of the INF. Broadcom names its firmware file there.
- Isochronous transfers are missing, so there is no sound over the headset
  profile. All devices stay powered on.

Adapters need an xHCI controller.

## I2C controllers and touchpads

Touchpads of current notebooks speak HID over I2C. In Windows the controller
driver comes from the vendor and everything above it from Microsoft. anyOS uses
the first and has its own replacement for the second:

- `drivers/nt/spb.rs` is SpbCx, the class extension for such buses. It describes
  the touchpad to the driver in the format of ACPI and hands it writes, reads
  and sequences.
- `kernel/src/drivers/input/i2c_hid.rs` finds the touchpad in the ACPI tables
  and runs the protocol. It works through the Windows driver if a package for
  the controller is installed, and otherwise through the built-in driver.
- `drivers/nt/dma.rs` has the DMA transactions of the framework.
- These controllers have only a shared interrupt pin. It stays off, and the
  interrupt routine is asked while a transfer runs.

Verified with unmodified drivers and an emulated controller,
`tests/drivers/i2c_pad.py`. It attaches to QEMU over vfio-user and has a
precision touchpad behind it. Pointer, clicks and the switch to precision mode
work:

| Driver | Emulated controller |
|---|---|
| Built into anyOS | 8086:02E8 |
| Built into anyOS | AMD, AMDI0010 in ACPI |
| Intel `iaLPSS2_I2C_CNL.sys` 30.100.2132.2 | Comet Lake, 8086:02E8 |
| Intel `iaLPSS2_I2C_ADL.sys` | Alder and Raptor Lake, 8086:51E8 |
| Intel packages for Skylake, Ice, Tiger, Meteor and Lunar Lake | 8086:9D60, A160, 34E8, A0E8, 43E8, 7E78, A878 |

If the Windows driver does not start, hangs, or no device works behind it, its
controller is reset and the built-in driver has it until the next start. The
same happens when the driver stops working later. Verified in a VM with
`tests/drivers/i2c_several.py --windows`.

The emulation follows public register descriptions and the needs of the drivers,
so this is no proof for a physical notebook. Not done yet: Windows drivers for
devices that exist only in ACPI, such as AMD controllers and special keys of
notebooks, for GPIO controllers (GpioClx), and touchpads on SMBus, which work as
a PS/2 mouse meanwhile.

## Display drivers

Work in progress ([#3105](https://github.com/brianmayclone/anyos/issues/3105)).
The code in `drivers/nt/wddm` starts display-only drivers and drivers with 3D.

| Driver, unmodified | Where | Result |
| --- | --- | --- |
| `viogpudo.sys` | Second card in a VM | Picture with every point compared |
| `nvlddmkm.sys` 621.47 | Physical RTX 5090 given to a VM | Starts about 15 s after the boot, reports 11 outputs, draws test pictures with every point right, stops cleanly |
| The same, Windows programs | The same card | Vulkan, OpenGL and Direct3D 11 draw a scene with every point right, about 320, 210 and 360 pictures per second |
| The same, Linux programs | The same card | `vkcube` and `glxgears` draw, about 580 and 150 pictures per second |
| The same, Mac programs | The same card | Metal draws and computes, see [MXE](mxe/README.md#metal) |
| `amdkmdag.sys` 32.0.21042.62, without a monitor | Physical AMD Radeon Graphics of a Ryzen processor (1002:13c0) given to a VM | Starts, 13 programs for Windows, Linux and macOS draw twice each with every compared point right, stops cleanly. The release 0.7.12302 did the same with 11 programs, version 0.7.12626 with 12 |
| `nvlddmkm.sys` 621.47, with a monitor | The RTX 5090 | A test picture in 1280x800 was seen on the monitor. **The desktop in 1920x1080 was seen on the monitor**, with Windows programs for Vulkan, OpenGL, Direct3D 11 and Direct3D 12 in turn on it, as long as the picture of the firmware was not on the card. With that picture on the card, as in every real computer, **the monitor stays black** so far |

These runs are from 2027-01-01 and 2027-01-02, with the physical card handed to a virtual machine. Only
the last row had a monitor at the card. Still open on the RTX 5090 (10de:2b85):

- If the firmware has started a picture on the card, the driver takes over its output, and the monitor is lit but black.
  Without such a picture the driver sets up an output itself, and the desktop is visible. What the log reads back is the
  memory of the card and not what the monitor shows. `display-head-test` logs which output is in use.
- The driver does not stop its card in time while a monitor is connected. anyOS then cuts it off and resets the card.
  The next driver then draws right pictures in the same running system, and the card was at rest 4.4 s after the
  restart of the computer was asked for. In version 0.7.12302 this works twice, and after the third cut anyOS starts the
  driver only after a restart of the computer. Since then the next start gets the former place of the image and the large
  blocks of memory: six changes in one run passed (2027-01-02), each with right pictures. About 12 MiB of memory per
  change are still lost until the next restart. After a crash of the driver the limit of three stays.
- In the first run of 30 minutes the processor still drew the desktop, and two programs were ended, because their
  addresses could not be changed. In a later one the card drew all 69104 pictures of the desktop with the glass effect,
  for more than 30 minutes and without a fault, while seventeen programs for Windows, Linux and macOS took turns and
  drew correctly 50 times. At its end the driver did not stop the card within ten seconds, and nobody looked at the monitor.
- Forger for Windows reached only 7 to 16 pictures per second in that run. Mesa asked for new memory for every picture.
  Since it uses its memory again, Forger draws 42 to 44 per second, though on a less busy computer. Forger as a program
  of anyOS stood still at its start, because one submission held 2101 copies into textures. Our Vulkan driver now
  submits after 128 of them, and Forger draws 60 pictures per second in 1280x720.
- The test program for Direct3D 12 found no device in the earlier runs. In the run with the visible desktop it drew.
- Linux programs with OpenGL stand still after about 4000 pictures. Mesa 22.3.6 of Debian leaves a semaphore behind for
  each picture, and anyOS gives a program 4096. OpenGL of macOS programs, with a newer Mesa, drew 5130 pictures and
  `vkcube` with Vulkan about 16000 without this.
- In three earlier runs the card drew wrong points, hung or did not answer at the start.

On the physical graphics unit of AMD (1002:13c0) the driver refused to start in the first run. In
the second one it drew for 18 minutes without an error, a reset or a return to the processor.
The desktop stayed on a screen of the virtual machine, and the card drew the programs:

| Program | Pictures per second | Longest picture |
| --- | --- | --- |
| Vulkan, OpenGL | 50, 53 | 57, 61 ms |
| Direct3D 11, Direct3D 12 | 60, 61 | 19, 46 ms |
| Godot with Vulkan, with Direct3D 12 | 51, 40 | 47, 54 ms |
| `vkcube`, `glxgears` in a window, in full screen | 115, 117, 81 | 95, 65, 58 ms |
| Metal, x86_64 and ARM64 | 43, 45 | 140, 169 ms |
| Forger | 15 to 17 | 264 ms |

The values are from the first round, for Forger from both. On 2027-01-02 the release 0.7.12302 itself ran there
for 15 minutes, with eleven programs twice each, its kernel, desktop and graphics parts unchanged. All runs passed, and every
compared point was right. Forger, `vkcube` and `glxgears` compare no points:

| Program | Pictures per second, both rounds | Longest picture |
| --- | --- | --- |
| Vulkan, OpenGL | 61 and 60, 60 and 56 | 40, 44 ms |
| Direct3D 11, Direct3D 12 | 63 and 63, 62 and 63 | 25, 32 ms |
| `vkcube`, `glxgears` in a window | 279 and 290, 125 and 149 | 23, 41 ms |
| Forger for anyOS | 39 and 41 | 112 ms |
| Forger for Windows | 21 and 20 | 148 ms |

On the same day 0.7.12626 ran once with twelve programs, again with every compared point right. Windows programs and Forger
were about as fast as before (Forger for Windows 16 and 21), but `vkcube` only drew 140 and `glxgears` 88 pictures per second. The reason is not known.
Version 0.7.12623 was slower in most programs while other work ran on the computer. The card shares the memory with the
processor, so its speed can only be compared on a computer that does nothing else.

Still open on this card:

- No monitor was connected. The desktop on such a card, a card that hangs and the return to the standard
  display were only tested with a model of it.
- Forger for Windows is slow. In the first of these two runs most of its time was spent in the program itself, the cause is not known yet.
- After the second round 250 MB less memory was free than after the first. The file cache had grown by 246 MB.
  In the run of the release it was 216 MiB less. At a model of the card the free memory hardly changed after the first of
  three rounds, and 356 MiB came back after five minutes of rest, so files that the system keeps explain it there.
- No run was longer than 18 minutes, and no other card of AMD has been tried.

Intel's driver has run on a model only.

The Intel 32.0.101.7092 display package imports both thread information
calls. WDDM can report basic information for the calling thread. A system
thread created by the driver can set its priority and reads the same number
back. The scheduler does not follow it: below the programs such a thread
could hold a lock and get no time, and the whole driver would wait. Ke calls
use the live object of that thread. Zw calls also accept the current-thread
pseudo-handle. No call changes another thread. AMD's query for disabled APCs
tracks the current IRQL. APC level and above disable all APCs. This
display environment has no guarded regions.

The same Intel package imports `BCryptSetProperty` and `BCryptKeyDerivation`
from KSECDD. AES providers and keys accept CBC and report it back. For PBKDF2
the driver must specify SHA-256 and a salt. Limits are 128 password bytes,
4096 salt bytes, 1 to 100000 iterations (default 10000) and up to 32 bytes
of output. Unsupported modes and parameters fail. Host tests use known
answers. The actual calls made by the Intel driver remain unverified.

NVIDIA 621.47 and 617.68 import `IoForwardIrpSynchronously`. A PCI
device can receive the caller's parameters in the next stack frame. The
return value reports forwarding. The request itself receives the bus status
and the number of bytes read from configuration space. Completion remains
with the caller. A host test models a synchronous bus and checks both
successful reads and rejected requests.

AMD imports `ZwEnumerateKey` and NVIDIA imports `ZwEnumerateValueKey`.
Basic key information lists direct children in the driver's volatile
store, with normalized names and no recorded write time. Value enumeration
reports basic, full and partial information for the package and the
driver's keys. It uses the same text and type conversions as value queries.
The store still limits newly created key names to ASCII.

The Quadro P520 package 32.0.15.7357 for the ThinkPad P15s imports
`RtlFindSetBits` and `RtlFindClearBits`. The host test covers a run
that crosses both the hint and a word boundary. It checks that neither
search changes the bitmap. This is an import check and a host test only.

Each display driver has 64 ETW registration slots. The configured
serial trace level belongs to that driver for its lifetime. With tracing
off, registration supplies a handle without an enable callback. Writes
check the handle in its own domain and skip the payload. This still uses
the existing lookup of the current driver thread. With tracing on,
`EtwProviderEnabled` and both write calls apply the same level limit and
allow all keywords. Unregistering or stopping the driver invalidates the
handles. The serial output does not preserve activity correlation or
support provider traits. Classic WPP remains separate.

The display service is permanent. With driver tracing enabled, a
`ZwUnloadDriver` request reports the status that rejecting the request
would give. A request for DxgKrnl would get `STATUS_INVALID_DEVICE_REQUEST`
because the built-in service has no unload routine. The trace omits the
service path. The current compatibility reply still returns success and
leaves the service loaded. Both viogpudo and NVIDIA import this function.
Compare startup and shutdown with each driver before changing the reply.
The [ZwUnloadDriver contract](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-zwunloaddriver)
describes the failure for drivers without an unload routine.

A display driver does not import `dxgkrnl.sys`. It opens the device
`\Device\DxgKrnl` and asks for the registration function with request 0x230043
(measured in viogpudo.sys). Drivers with 3D use the requests 0x23003F and 0x230047
(measured in nvlddmkm.sys). anyOS offers the interface of WDDM 2.7, which belongs to the Windows
build it reports.

Such a driver needs an order for each start. `/System/Drivers/nt.display` has
it in one line: place, device, subsystem, revision, and the SHA-256 of the
driver file.

    01:00.0 1af4:1050 1100:1af4 01 <64 hexadecimal digits>

The word `look` at the end only starts the card and asks about it, without work
for it. The log then lists the functions that the driver calls and the answers
that failed. The word `trace` does the same with work. `tests/drivers/nt/card.py` starts a VM for this, `--rehearse` with a
virtual card.

An order that ends with `live` starts the driver in the running system, and
`live second` does the same with another test picture. `second` alone shows that one at
the next start. No point of it has the color of the first, so a picture that stayed is
noticed. Both pictures appear on the first output with a monitor. A card with 3D copies
the picture back from its memory, and the log says how many points are wrong there.

A driver may report a monitor while it is still asked for it, and give the older answer.
After such a report it is asked again, up to five times in all. Only its answer counts.
If a monitor is needed, a driver that calls all outputs free is also asked again without a
report, the third time so that it may disturb pictures. The desktop needs one, and so do
orders with `first` for the usual test picture or `second`, also after `live`. `first` may
follow `trace` as well. An error is never a reason to ask again.

A driver with 3D finds the devices of the PCI bus and may change the configuration
of its own card only. Registry keys that it makes are kept in memory until the
computer stops. The driver may call ACPI methods of its own card
and of the devices below it, with `DxgkCbEvalAcpiMethod` or the requests of `acpiioct.h`. On a
notebook the BIOS of the second card (`_ROM`) and its power settings (`_DSM`) are often only there.
The power worker runs them, and the driver waits up to five seconds. A card that the
firmware does not describe gets the answer "not supported".

The order is deleted before the driver is loaded. An order that lies there when
anyOS starts leaves a card with an active built-in driver alone. Other threads reach the driver only through
`Adapter::request`, which runs their work on the thread of the card.
### Stopping and starting again

`cards.rs` stops a driver in the running system, and another start may follow
without a restart of the computer.

1. New calls of programs for this card are refused, and those that run are finished.
2. The picture and then the signal of the output end, its path is removed, and the driver
   hears that the monitor sleeps. On the card that showed the picture of the firmware the
   output stays on instead, and the driver hands it over.
   Then the driver stops its card itself (`DxgkDdiStopDevice`, `RemoveDevice`, `Unload`).
   It has 12 seconds for this. After that it is cut off and the card is reset.
3. Programs lose the memory of the card. Their fences then read as finished, as on
   Windows, so nobody waits for ever. Each further call returns an error.
4. The system waits for the threads of the driver and resets the card.
5. If no thread is left in the driver and the card was reset, the place of its image and its
   large blocks (`cellar.rs`) go to the next start of the same file for the same card. Without
   a reset, as with a card that cannot do it, they stay, and three such images are the limit.

A stop during the start waits until the driver has drawn its test picture, or has ended.
One that fails the test stops its card itself and is not cut off meanwhile.

The system owns the message interrupts of a graphics card. A driver that writes to their
switches in the configuration space, as after a reset of its card, leaves them as they
were. Once a second the system looks whether they still stand, and sets them again if not
(`wddm/messages.rs`).

The watch of a card cuts a driver off that does not answer for ten seconds. That also
holds for a reset or a single routine for interrupts, deferred calls or timers that takes
so long, during the start as well. The start as a whole may take two minutes. The watch
counts time in which the whole computer stood still only in part. It belongs to one start
and never ends the driver after it.

The threads of a driver have the priority of programs, except the one for interrupts.
So a driver in a loop takes no more of the processor than a program does.

If a thread does not come back from the driver, the card stays off the bus and gets no
other driver until the computer starts again. This also holds after a crash.

On a GeForce RTX 5090 the driver has stopped its card in order three times, in half a
second to seven seconds, and once it started again in the same system and drew right
pictures. No program had used the card. AMD's driver has stopped a real card in order once,
after programs had drawn on it for 18 minutes. Everything else here ran with the model card
of the tests only.

### Memory and work of drivers with 3D

`engine` holds the programs, addresses, allocations and queues of one card. It
runs on the thread of the card only. After a hang the card is reset and every
program has to start anew.

While such a driver sets up a process, device or context, it can ask for memory of
its own, map it into the program's addresses, fill it, and keep addresses for
itself. Only calls on the thread of the card get an answer. One such allocation can
have 32 MiB at most if the driver has to fill it. For the context of the system, which
moves all memory, it can ask only while that is made (`engine/own.rs`). The processor
empties and shows that memory, and the driver fills it as the first work of the card.

A program can also give pages that it already has. They only appear in an aperture
and are never copied, and they stay taken until the card cannot reach them.

An output shows a picture from memory of the card (`engine/screen.rs`). The driver
describes it and keeps its layout to itself. So the system writes to a second picture
with known rows, and the driver makes the commands that copy the changed parts. After
a reset the screen is lost like any program and has to be made again. The way to an
output ran with the model card of the tests only so far, because no monitor was connected to the RTX 5090.

The card can also copy that picture back into one with known rows (`engine/readback.rs`).
At each start of the engine `proof.rs` draws a picture that way, compares every point and
writes the result to the log. It needs no monitor, and does not show that an output works.

A program can look at the values of its fences and at locked memory without asking.
Locked memory stays where it is, and after a reset its room is given to nobody else
until it is unlocked. The part for programs has to take its pages out of the program
before it unlocks. Fences need a card that writes 64 bits at once.

These cards are refused for now: page tables or paging buffers outside the
memory that the interface names for them here (page tables on the card, paging
buffers in memory of the computer, which a driver may also name by its aperture),
page tables changed through addresses of the card, and segments with holes.

Large cards show the processor only the parts of their memory that somebody asks
for (`engine/windows.rs`, the CPU host aperture). The range for protected video is
never used. Page tables name pages of the computer directly. Only what parts of the
card use without page tables, such as a picture for an output, gets a place in the
aperture as well.
So are cards whose memory is neither behind a BAR nor given to the driver by
anyOS, such as memory that the firmware keeps for integrated graphics.
Hardware scheduling is not offered. The RTX 5090 was refused at first, with two
segments and three levels of tables. Whether cards of AMD or Intel fall under
this is not known.

| Test | What it covers |
| --- | --- |
| `tests/drivers/nt/wddm.rs` | Order, registration table and layouts, on the host |
| `tests/drivers/nt/wddm_methods.rs`, `tests/power/graphics.c` | Methods of the firmware: the structures of the driver, and the interpreter with a model of a notebook, on the host |
| `tests/drivers/nt/rtl.rs` | Runtime routines that the drivers of NVIDIA and Intel import, on the host |
| `tests/drivers/nt/card.py` | A driver on a real card that is given to a VM, or a rehearsal without one. With `--forger` the game Forger plays on it through the graphics service |
| `tests/drivers/nt/power_cut.py` | Power cuts, crashes, hangs, stops and new starts of a driver in a VM. The case `held` needs a kernel with the feature `display-held-test`. `lit` has a monitor that has to sleep before the driver stops. `spins` and `begins` let a routine run for ever, `asked` stops a driver during its start, `firmware` gives the BIOS of the card only through ACPI (needs `iasl`), `taken` lets a driver take over the picture of the firmware and needs a kernel with `display-firmware-picture-test`, `moved` compares both test pictures. `hybrid` is a notebook: the driver of the second card fails and the desktop stays on the first. It needs `--cards` with the numbers of both cards, and a kernel with `display-disguise-test` built with the same numbers in `ANYOS_TEST_CARDS` |
| `tests/drivers/nt/display.py` | An unmodified viogpudo.sys on a second card in a VM |
| `tests/drivers/nt/wddm_memory.rs`, `wddm_paging.rs`, `wddm_schedule.rs`, `wddm_work.rs`, `wddm_full.rs` | The parts of the engine, on the host |
| `tests/drivers/nt/wddm_driver.rs` | The engine with the test driver `gpusim.c`, whose card exists only in memory, on the host |
| `tests/drivers/nt/engine.py` | The same driver as a `.sys` file in a VM. The case `order` needs a kernel with the feature `display-engine-guest-test`, `second` does not |
| `tests/drivers/nt/wddm_lifecycle.sh` | Linux x86-64 host check before a release. Four starts of the simulated adapter, eight frames each. Two program contexts queue work behind one fence. Check completion, every pixel after presentation and cleanup before each restart. One thread drives both queues. Compilation and execution share a 110 second timeout. |
