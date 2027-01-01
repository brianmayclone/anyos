# Device Manager

Open **Applications → Device Manager** (**Gerätemanager** in German). Allow device
access when prompted. Expand a class to see its devices, select a row to inspect
it, or search for a device name or hardware ID. Use **Refresh** after connecting
or removing hardware. Classes appear only when the system has entries for them.

A yellow exclamation mark identifies an unbound device. A red cross indicates
a failed initialization. Two adapters with the same
hardware ID can have different drivers or states. Use the PCI address to tell
them apart. A composite USB device can expose several interfaces.

* **Driver bound** means the kernel registered a driver or a class probe succeeded.
  A network adapter may still need configuration or firmware.
* **Detected** covers hardware managed by enumeration, on-demand interfaces and
  sources without a separate driver result. A missing reading stays unknown.
* **No driver** means there is no binding, including when a candidate declined.
* **Failed** means a driver reported an initialization error.

## Finding a driver

For a screenshot, expand the device class and select the device with the yellow
exclamation mark or red cross. The inspector shows its status and **Search ID**
(**Suchkennung** in German). Use that ID in a web search, or look up the
four-digit vendor and product codes in a PCI or USB ID database.

* **PCI** shows a search term such as `PCI\VEN_1B36&DEV_0005`. The
  `SUBSYS_` value, when available, identifies the board variant. Include it
  in the screenshot together with the class code and revision. The PCI
  address distinguishes identical functions in different slots.
* **USB** shows a search term such as `USB\VID_0403&PID_6001`. Include the
  interface number and class for composite devices. The device release
  (`bcdDevice`), USB specification version (`bcdUSB`) and device class come
  from the device descriptor. Scroll down for the configuration and
  endpoints of the default alternate setting. Each endpoint lists its address,
  direction, transfer type and the hexadecimal descriptor fields
  `bmAttributes`, `wMaxPacketSize` and `bInterval`, in that order.
* **ACPI TPM2** shows the firmware table and its start method. These identify
  the programming interface. The chip model may require other sources.

Select a PCI device with a yellow warning or failed initialization. Choose the
globe to search for signed drivers for the installed anyOS build. Hardware
IDs are matched locally. Review the proposed package before downloading it.
The local package button searches a folder with all its subfolders. It offers
the anyOS drivers and the [Windows packages](windows-drivers.md#packages) that
fit the selected device. An anyOS package contains `Info.conf` and the driver.
A search needs no rights. Both installation paths require an administrator and apply to **all devices
with the matching PCI ID**. Eligible unbound character devices can become
available immediately. Check **Driver bound** and the new device path.
Older system builds, including the original 0.4.2786 media, require a
restart. An active driver keeps its resources until restart even if its
package is removed. Remove a previously installed optional package before
replacing it.

Opening an `.inf` file selects the device it fits and shows the package, also
when the setup of a Windows program hands it over. Packages of graphics cards
are stored without being started. The same button then plans or calls off one
test at the next start. See [Graphics packages](windows-drivers.md#graphics-packages).

A missing catalog means no list is published for this exact build. A search
with no match means the signed list had no compatible package. USB drivers
and integrated GPU drivers still ship with the OS. See the [package and
publication guide](externe-treiber.md#online-suche-und-einzelpakete).

## Class coverage on x86-64

This audit maps the [class tree](../libs/libdevices/src/model.rs) to
[PCI probes](../kernel/src/drivers/pci_drivers.rs), [USB interfaces](../drivers/usb/mod.rs)
and platform sources. Each row describes the implementation available for that family.
A single successful VM probe cannot establish coverage across physical models.

| Classes | Available paths | Limits and follow-up |
| --- | --- | --- |
| Display adapters and monitors | Boot framebuffer, Bochs, VMware, VirtualBox and VirtIO display paths, connected output modes. [Intel firmware display](../drivers/gpu/intel/display.rs) requires an exact GOP owner for non-VGA 03:02 or 03:80 controllers. | Retaining a firmware mode gives no assurance of GPU acceleration or external display support. |
| Sound and multimedia | HDA, AC'97, selected xHCI USB Audio 1/2 PCM playback modes | The selected playback interface reports its own result. USB MIDI streaming is [#1143](https://github.com/brianmayclone/anyos/issues/1143). |
| Cameras and printers | USB video mode discovery and on-demand capture, USB printer bulk output | Enumeration does not validate capture formats or printer page languages. |
| Network adapters and Bluetooth | Selected PCI NIC families, VirtIO, USB CDC ECM, CDC NCM and Bluetooth HCI | [Notebook limits](notebook-hardware.md) include Wi-Fi. RNDIS needs a transport. CDC NCM supports NTB16 without CRC on OHCI and xHCI, with a 4096-byte transfer limit. See [#1139](https://github.com/brianmayclone/anyos/issues/1139). |
| Drives and storage controllers | IDE, AHCI, NVMe, SDHCI, LSI Logic, VirtIO and VMware SCSI, USB Bulk-Only Transport and [USB Attached SCSI](../drivers/usb/uas.rs) | UAS requires a dedicated default interface on xHCI and a direct-access disk using 512-byte sectors at LUN 0. |
| USB controllers and devices | UHCI, OHCI, EHCI, xHCI, hubs | Initial OHCI support covers one controller and control, bulk and interrupt transfers. Isochronous transfers remain open. |
| Keyboards, pointing devices and other input | PS/2, USB HID including six-key and selected NKRO bitmap keyboards with optional report IDs, precision touchpads, selected I²C HID, VirtIO | Test unusual reports, downstream hubs and firmware-specific touchpads individually. |
| Ports | Serial devices, USB CDC ACM and [optional PCI 16550A](../drivers/serial/pci16550/README.md) for virtual single, dual and quad UARTs | USB bridges with vendor-specific protocols need separate drivers. |
| Processors, memory, system devices and other devices | CPU and memory summaries, HAL and PCI enumeration | PCI bridges normally need no separate binding. Unknown functions retain their IDs. |
| Security devices | TPM2 table and [native TPM 2.0 CRB probe](../drivers/platform/tpm2.rs) | Only ACPI start method 7 with the standard locality-zero page and in-page buffers can bind. Other methods remain visible without a driver. |
| Sensors, fans and power | CPU and SMBus thermal sources, ACPI battery and PNP0C0B fan discovery | The restricted AML decoder accepts a subset of firmware definitions. A fan can be present without readable RPM. No fan control. |
| SMBus controllers | Intel and selected AMD layouts | Only the controller selected during initialization is marked bound. No register guesses for unknown vendors. |

## Verification

The shared UEFI baseline at `06f15fd3c489` with the test kernel and app injected
showed 19 entries in the standard-user desktop test. The two intentionally
unbound PCI test functions produced two warnings. A second Q35 configuration
bound Intel 8086:2930 at 00:1f.3. The separate ABI test below checks a bound NIC,
two PCI slots, short buffers, a bound USB keyboard and synthetic fan and TPM2
tables. It does not communicate with a physical TPM.

Run from the repository root with a [current shared baseline](compat-vms.md)
containing the inventory kernel. The ABI test uses a disposable overlay.

```sh
out=$(mktemp -d)
rustc +stable --edition 2021 --test tests/drivers/platform.rs -o "$out/platform"
"$out/platform" >"$out/platform.log" 2>&1
rustc +stable --edition 2021 --test libs/libdevices/src/model.rs -o "$out/model"
"$out/model" >"$out/model.log" 2>&1
PYTHONPATH=build/common-base/python python3 tests/drivers/inventory.py --output "$out/guest" >"$out/inventory.log" 2>&1
```

The CRB driver issues one fixed `GetCapability` query for the family indicator
at boot. A valid TPM 2.0 response registers `/dev/tpm0`. The HAL exposes the
cached indicator and rejects writes and ioctls. Refreshing the inventory never
sends commands. To test binding, install `swtpm` on the test host and run the
following with a baseline containing the driver. This boots three disposable
Q35 snapshots with CRB, TIS and no TPM. The first two use temporary software
TPM state. No host TPM device is attached.

```sh
PYTHONPATH=build/common-base/python python3 tests/drivers/tpm2.py --output "$out/tpm2" >"$out/tpm2.log" 2>&1
```

The UAS driver uses a single outstanding command. High-Speed devices signal
readiness on the status pipe. SuperSpeed devices need stream support on xHCI,
the status pipe and both data pipes. Devices that expose UAS only through
another alternate setting keep their default transport. The disk size must
fit READ CAPACITY (10). After an incomplete transfer, reconnect the device
before attempting further I/O to avoid replaying an uncertain write.

The following test uses temporary 16 MiB media in disposable guests. It
compares 131 sectors with the backing file, exercises ring wrap with 260 reads,
checks unplug and repeats the transfer with Bulk-Only Transport. A fourth
guest disables xHCI streams and checks that the SuperSpeed UAS disk stays
unbound. Physical USB bridges have not been tested.

```sh
rustc +stable --edition 2021 --test tests/drivers/uas.rs -o "$out/uas"
"$out/uas" >"$out/uas-host.log" 2>&1
PYTHONPATH=build/common-base/python python3 tests/drivers/uas.py --output "$out/uas-guests" >"$out/uas-guests.log" 2>&1
```

The device capability gates the inventory calls. Sysinfo 17 extends the
80-byte PCI record from command 14 to 88 bytes. Sysinfo 18 extends the
32-byte USB interface record from command 13 to 200 bytes. Both keep the
original record as their prefix. The inspector uses the original commands
on older kernels. The inventory excludes serial numbers, PCI BARs, DMA
addresses and TPM control area addresses. See the
[typed accessors](../libs/stdlib/src/sys.rs).

### USB arrival notifications

Connect a USB peripheral after login. The desktop waits for two consistent
samples about a second apart. A dock with several newly bound peripherals
produces one banner. Composite devices count once. The initial inventory,
hubs alone and interfaces without a successful driver binding stay silent.
A network adapter banner confirms attachment only. Check network settings
for a working connection.

The desktop reads the cached interface list on USB inventory changes.
If the list fills the 256-interface limit, notifications pause until a
complete snapshot can be taken. Very brief disconnections between samples
may be invisible when the same USB address is reused.

### USB-C connectors on x86-64

Search for `USB-C` in Device Manager. A connector reports its panel, host
PCI address, root ports, retimer count and the capabilities declared by
firmware. With a matching active xHCI controller, **Refresh** also
shows the vendor and product ID of an enumerated device on a matching root
port. A missing device ID says nothing about charging or video activity.

The [native decoder](../drivers/platform/usb_c.rs) reads static `_UPC` and
`_PLD` values from checksummed DSDT and SSDT tables, following
[ACPI 6.6 §9.12](https://uefi.org/sites/default/files/resources/ACPI_Spec_6.6.pdf#page=692).
It follows a direct PCI controller under a segment-zero root bridge, a root
hub with address zero and visible downstream ports. Identical location and
capability descriptors on the same controller group USB 2 and SuperSpeed
ports into one connector. The current reader accepts literals, local names
and simple constant-return methods. Dynamic AML, cross-table references,
PCI bridges and missing location data may leave connectors unlisted.

`sysinfo(19)` requires the existing device capability. It returns up to
32 records of 12 bytes. Each contains the controller bus, device, function,
three one-based root-port slots (zero for unused), connector type, capability
bits (retimer count in 0–1, DP Alt Mode in 3 and USB4 in 4), panel, group
token, position and the registry key of the controller’s first root port.
Zero means no live association. Device Manager matches the PCI function
before translating local port numbers. Devices behind a hub have their
own keys and cannot be mistaken for directly connected devices.

On x86-64 systems with a USB4 PCI host, the AML worker queries the
system bus and USB capabilities through [ACPI _OSC](../drivers/usb4/osc.h).
The boot message `DP tunneling offered` means that firmware returned the
DisplayPort control bit during a query. Firmware retains ownership. UCSI
role negotiation, live USB3 and DP tunnel creation and hotplug recovery
remain open.

#### DisplayPort discovery

The [DisplayPort driver](../drivers/gpu/displayport.rs) reads receiver
capabilities, the EDID base block and its first extension over a powered
single-stream AUX channel. Its USB4 tunnel query reports the estimated
and allocated bandwidth separately when allocation mode is active.
For an active 8b/10b link the SST probe checks clock recovery and
equalization on every configured lane, interlane alignment and receiver
synchronization. It reads the link configuration before and after the
status registers to detect retraining. A failed status read leaves a
valid EDID usable if the connection generation is unchanged.
Discovery never requests bandwidth or changes a route. Discovery runs outside
the GPU lock. A changed hotplug generation invalidates the probe.
A failed primary AUX probe suppresses the boot monitor fallback, even
on timeout, to avoid showing a stale monitor.

GPU drivers must supply a live, exclusively reserved channel through
`GpuDriver::displayport_aux`. The [Intel backend](../drivers/gpu/intel/port.rs) supports probing a
single firmware-enabled Type-C SST scanout on selected Alder Lake-P and
Raptor Lake-P integrated GPUs. It checks GOP ownership, active routing,
a stable hotplug signal and AUX power before a transfer. Multiple active
transcoders, an unpowered port or a pending hotplug event prevent a probe.
Register simulations cover direct and tunneled AUX. Physical operation
is unverified. AMD and NVIDIA firmware framebuffers have no AUX transport. On boot the UEFI loader checks for
[active EDID](https://github.com/tianocore/edk2/blob/master/MdePkg/Include/Protocol/EdidActive.h)
on the selected GOP handle only. It can forward the 128-byte base block
of a monitor already active in firmware. This does not enable another
display or change the mode. VirtIO can return both EDID blocks in one
response and exercises the monitor registry independently of AUX.

To run the scripted transport tests from the repository root, use

```sh
rustc --edition 2021 --test tests/drivers/displayport.rs -o build/test-displayport
build/test-displayport
```

Set `ANYOS_TEST_EDID` to a local EDID path and pass `--include-ignored`
to check an actual monitor record as well. This tests identification
data only. Physical validation still requires an active AUX driver,
a USB-C display or dock, an external picture, repeated unplug and
reconnect, and simultaneous traffic through the USB hub.

#### Reproduce the connector test

With ACPICA iASL installed, run from the source root

```sh
mkdir -p build/usb-c-test
iasl -p build/usb-c-test/ports tests/drivers/usb_c.asl
USB_C_AML="$PWD/build/usb-c-test/ports.aml" rustc --edition 2021 --test tests/drivers/usb_c.rs -o build/usb-c-test/test
build/usb-c-test/test
```

On an isolated test guest with PCI slot 7 available, add
`-acpitable file=build/usb-c-test/ports.aml`,
`-device qemu-xhci,addr=07.0,id=usb4,p2=4,p3=4` and
`-device usb-tablet,bus=usb4.0,port=1,id=tablet`. The synthetic topology
reports one left connector with ports 1 and 5. Check the tablet ID on
port 5. Remove it with `device_del tablet` in the monitor and refresh.
Only the device line should disappear. Reattach with
`device_add usb-tablet,bus=usb4.0,port=1,id=tablet` and refresh again.
This exercises enumeration and removal with a synthetic SSDT and virtual
xHCI hardware. Physical USB-C docks still need separate testing.

#### USB-C display checks on hardware

1. Boot once with the monitor already connected to the dock and the
   correct input selected. Leave the notebook panel open. Record which
   screen shows the firmware logo and which shows the anyOS desktop.
2. Open Device Manager and look for the USB4 host interface and the USB-C
   port. A PCI class 0C:03:40 entry means a host interface is visible.
   A USB hub can work without one. A firmware capability describes the
   connector even if no live link exists.
3. In the boot log, look for `[USB4]`, `[DP]` and `Monitor detection`.
   The graphics line identifies the PCI function used by GOP. The Intel
   route line reports direct or tunneled AUX routing already active at
   probe time. Successful DPCD and EDID reads identify a sink. Check the
   picture on the monitor separately. Keep full logs and EDIDs private.
4. Repeat with the monitor connected after login. Compare the picture,
   keyboard input and network connectivity before and after unplugging
   and reconnecting the dock. A picture inherited from firmware alone
   does not verify link training or hotplug.

The [USB4 path controller](../drivers/usb4/dp.rs) and
[configuration packets](../drivers/usb4/config.rs) are tested with a
simulated host and a single downstream router. The code requires an
exclusive reservation including link bandwidth and credits. The
[NHI ring transport](../drivers/usb4/nhi.rs) has simulated tests for
descriptor wraparound, stale generations, timeouts and plug events.
It requires exclusive control and a pinned DMA page. The kernel does
not attach it to a live controller yet. Ownership transfer, allocation
of router resources and physical monitor validation are outstanding.
Do not infer a working tunnel from the USB4 host entry.
