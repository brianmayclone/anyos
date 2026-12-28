# x86-64 notebook bring-up

[Issue #19](https://github.com/brianmayclone/anyos/issues/19) tracks the baseline.
On a ThinkPad P15s Gen 1, the USB installer in 0.4.3186 accepted Enter and
Escape on the built-in keyboard. Both the touchpad and the TrackPoint moved
the pointer. These inputs had failed in 0.4.3171. The test did not identify
the touchpad transport or verify multitouch gestures.

| Area | Available path | Test evidence and limits |
| --- | --- | --- |
| Display | Intel, AMD and NVIDIA can retain the firmware's linear 32-bit GOP/VBE mode. On hybrid systems use the GOP owner or a single unambiguous display. | Fixture tests cover padded rows and a framebuffer above 4 GiB. Selected Intel Gen6/7 devices can attempt the [2D self-test](#graphics-on-multi-gpu-systems). Physical acceleration, mode switching and external output remain unverified. |
| Ethernet | Existing e1000, Intel igc and Realtek RTL8168/RTL8125 families. USB CDC-ECM now follows the communications interface's Union descriptor, selects the data alternate setting and polls xHCI bulk IN asynchronously. | Synthetic composite and truncated descriptors tested. Needs physical DHCP, sustained RX/TX and reconnection tests. One primary NIC. ECM needs the first selected USB configuration, a valid MAC string and a directly connected adapter. CDC NCM has a separate NTB16 path tested with emulated DHCP and unplug on OHCI and xHCI. Remote NDIS 1.0 uses a separate transport with xHCI and OHCI guest coverage. See the [network checks](../drivers/network/README.md) for the scope of USB tests. |
| Intel wireless | [Intel WLAN preflight](intel-wlan.md) covers AX200, selected AX201 variants, AC 9260, AX210 and AX211. The driver reads the live hardware radio switch and checks the matching firmware image against its packaged digest and layout. | All firmware packages have offline checks. Run `wifi firmware` and `wifi selftest`. The [installer test](intel-wlan.md#intel-wi-fi-installer-test) offers an explicit scan or manual client mode for AX200, AX201, AX210 and AX211. Physical connectivity is unverified. See [#23](https://github.com/brianmayclone/anyos/issues/23). |
| USB input | Boot keyboards and mice, six-key and selected NKRO bitmap report keyboards with optional report ID, report-protocol pointers, tablets and precision touchpads. On xHCI, compatible touchpads can switch from mouse emulation to multi-contact reporting. | Synthetic numbered keyboards with both layouts opened Terminal and detached on xHCI. A synthetic dual-mode device moved the guest cursor and detached cleanly. Host tests cover stationary clicks, drag, lift, palm filtering and two-finger scrolling. Downstream xHCI hubs, vendor protocols and physical touchpads remain unverified. |
| Realtek wireless | RTL8852BE (10ec:b852) has a passive 2.4 GHz scan path on channels 1–13. A register model checks tuning on both receive chains. The kernel checks the [pinned image](../third_party/ORIGINS.md) before accessing the radio. | Physical reception on the LOQ is unverified. Transmission and association remain disabled. See [#1867](https://github.com/brianmayclone/anyos/issues/1867). |
| Realtek Wi-Fi 7 | RTL8922AE (10ec:8922) runs the [vendor driver](realtek-wlan.md) as a station on 2.4 and 5 GHz, open or WPA2-Personal. It starts on every boot. | A physical card passed through to an anyOS VM joined WPA2 on 5 GHz, obtained DHCP and loaded files. 2.4 GHz is unreliable at weak signal. Not tried on a machine that boots anyOS directly. See [#2012](https://github.com/brianmayclone/anyos/issues/2012). |
| Internal pointing device | PS/2-compatible firmware mode if provided, including four-byte IntelliMouse and Explorer wheel decoding. | Explorer side-button bits tested. A narrow ACPI and DesignWare path for internal I²C-HID devices is described below. Pointer movement confirmed on the P15s. Clicks and the transport remain unverified. See [#22](https://github.com/brianmayclone/anyos/issues/22). |

## Checking the RTL8852BE on a notebook

Run `wifi status`, then `wifi scan`, then `wifi status` again. The last
command reports the driver stage, last channel attempted, decoded packet
count and beacon count. A complete passive sweep covers channels 1 through
11. Beacon counts include repeated broadcasts. They can exceed the number
of distinct networks. Signal strength comes from the
stronger receive chain of a matching PHY report. A dash in the signal
column indicates that no matching measurement was received.

An invalid DMA position stops the radio. A scan that loses its radio returns
an error. A successful empty scan alone cannot establish that the receiver
works. Test near a known 2.4 GHz access point on a supported channel. When
reporting a failure, share the Realtek status line and omit network names
and hardware addresses.

## Reproduce

From the repository root, use a temporary working directory for logs and test binaries.

```sh
out=$(mktemp -d)
rustc +stable --edition 2021 --test tests/drivers/notebook.rs -o "$out/notebook" && "$out/notebook" >"$out/notebook.log" 2>&1
rustc +stable --edition 2021 --test tests/graphics/amd.rs -o "$out/display" && "$out/display" >"$out/display.log" 2>&1
rustc +stable --edition 2021 --test tests/drivers/usb_classes.rs -o "$out/hid" && "$out/hid" >"$out/hid.log" 2>&1
disk=build/common-base/current/anyos-uefi.img
python3 -B tests/drivers/xhci.py --disk "$disk" --log "$out/serial.log" >"$out/usb.log" 2>&1
python3 -B tests/drivers/precision.py --disk "$disk" --log "$out/pad.log" >"$out/precision.log" 2>&1
python3 -B tests/drivers/precision.py --reject-mode --disk "$disk" --log "$out/fallback.log" >"$out/mouse.log" 2>&1
```

The USB tests need an up-to-date UEFI image, OVMF, KVM and QEMU. They run
in snapshot mode without networking. The precision test requires QEMU
`usb-redir` and a test login. A synthetic device on a private Unix socket
advertises a boot mouse first. It sends contact reports only after receiving
the correct mode request. The test compares desktop cursor positions and
checks removal. With `--reject-mode` the device stalls the class request
and waits for the boot mouse protocol before sending relative motion.
The tests never open a physical input device.

On physical machines record the model generation, controller and device
families, boot mode, firmware display size and pitch. Test cold boot, edges
of the screen, click and drag, lift and recontact, unplug while idle and
suspend/resume. For Ethernet test DHCP, local bidirectional transfers,
idle and cable reconnection. Keep identifiers, credentials and raw logs private.

The [xHCI scheduling reference](https://github.com/torvalds/linux/blob/master/drivers/usb/host/xhci-mem.c)
covers interval conversions. [CDC request definitions](https://github.com/torvalds/linux/blob/master/include/uapi/linux/usb/cdc.h)
describe Ethernet filter bits. The [Intel firmware format](https://github.com/torvalds/linux/blob/master/drivers/net/wireless/intel/iwlwifi/fw/file.h)
defines the TLV header and section types used by the offline check.

## USB keyboards

For report-only keyboards, the driver checks the keyboard application
collection, modifier usages and the layout of the following key fields.
The six-key array layout has one reserved byte and six 8-bit slots. Numbered reports must fit the interrupt endpoint, including their ID.
Other IDs leave the keyboard state unchanged. This covers the common layout
from [USB HID 1.11, Appendix B](https://www.usb.org/sites/default/files/hid1_11.pdf).
For N-key rollover (NKRO), the modifier byte must be followed by a
byte-aligned bitmap of keyboard usages starting at zero and ending before
usage 224. Error usages, overlapping modifiers and incomplete packets are
ignored. Split bitmaps and vendor-defined layouts remain unsupported.

Use `tests/drivers/precision.py --keyboard --disk <overlay> --log <log>`
with a private UEFI overlay. Replace `--keyboard` with `--bitmap` to test
a 112-bit report. The synthetic xHCI device types the name of
Terminal and disconnects while Enter is held. The host tests in
`tests/drivers/usb_classes.rs` exercise wrong report IDs, packet limits,
malformed descriptors and shared key release.

## Precision touchpads

The USB and I²C paths share a decoder for up to five fingers. It uses
contact IDs across reordered slots and combines split reports. The first
contact after lift or a change of identity establishes a fresh position.
Two fingers scroll vertically. A cleared confidence bit excludes a palm
from tracking. The physical button continues to report stationary clicks.

When the device advertises a dedicated [Input Mode feature](https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/touchpad-configuration-collection),
the driver requests mode 3. It avoids overwriting unrelated controls that
share a report ID. The I²C transport sends the entire feature write, including
an extended report ID when needed, as one transaction. Following a device
reset, the worker releases held buttons and repeats the mode switch.

## Installer input

Before changing any disk, check the arrow keys in the UEFI menu. On the
welcome screen, press Enter to reach the license page and Escape to go back.
Move the pointer, click a control and check the keyboard layout. Record the
keyboard, pointing stick, touchpad and external USB results separately.

On a normal boot, anyOS checks UEFI text input device paths and ACPI keyboard
IDs before accepting a negative FADT controller flag. A matching keyboard
allows the [i8042 driver](../kernel/src/drivers/input/ps2.rs) to probe both
ports after PCI handoff. Static ACPI compatible-ID packages are checked
alongside single IDs. After the scheduler starts, the AML worker checks
keyboard IDs, device and parent status and current resources. A single
enabled AT keyboard at ports 0x60 and 0x64 with edge-triggered, active-high
IRQ1 can trigger a probe skipped due to the FADT. Active keyboards are
left alone. The explicit **P** opt-out still takes precedence.
The driver tolerates rejected optional commands, restores each responding
port and sends Caps Lock LED updates without waiting in an interrupt handler.
The PIT and bootstrap CPU's local APIC timer share one rate-limited check
for lost interrupts.

If the ACPI tables name a PS/2 keyboard but no PS/2 mouse, the kernel starts
the keyboard alone. It then uses only the configuration byte and the usual
keyboard commands, none for the ports. If that fails, both ports are tried as
before. The handover chosen with **K** at the start skips this way. The end of a
list of I²C touchpads may name a mouse and does not count.

Computers with an embedded controller repeat the setup of both ports once
ACPI mode is on and the controller's events are served, unless a key has
already arrived. An I²C controller that firmware leaves without an address
gets one that nothing else can occupy. The page right above the last registers
in use comes first, since the firmware forwards that range. Pages below the
lowest registers follow, above and below 4 GiB. A range may start exactly at
the graphics card, so an address below it can lie outside.
The driver keeps it only if the controller identifies itself there. Neither
step has been confirmed on the LOQ.

A [Linux log of a LOQ 16IRH8](https://linux-hardware.org/?probe=4bebc58063&log=dmesg)
shows the same conditions: a PS/2 keyboard without a mouse port, an I²C
controller at 00:15.0 without an address, which Linux places at 0x4202128000,
and the touchpad ELAN0001 (04F3:327E). It also lists two built-in USB keyboards
of ITE, 048d:c983 and 048d:c986. Which of the three delivers the keys is not known.

If the internal keyboard works in UEFI but fails in Setup, press **K** at
the UEFI splash on the next boot. Where xHCI reports USB legacy support, K disables legacy SMIs after
the OS obtains ownership and the BIOS releases its semaphore. The interrupt
mask follows [Linux xHCI handoff](https://codebrowser.dev/linux/linux/drivers/usb/host/pci-quirks.c.html#1215).
On 51e8 systems with a UEFI AT keyboard path, tap and release the internal
Space key during both **Tap SPACE** prompts. Each lasts up to two seconds.
The first check precedes ACPI initialization. The second follows PCI driver
binding. If the second check sees a translated press and release, K keeps
the controller untouched, skips the auxiliary mouse probe and suppresses
the late scanning command. USB and I²C remain available. Otherwise,
with an AT device path, K uses the translated
notebook sequence from [Linux atkbd](https://github.com/torvalds/linux/blob/master/drivers/input/keyboard/atkbd.c).
It explicitly clears the keyboard clock inhibit bit and enables the port.
After the keyboard acknowledges scanning suspension, the driver verifies
clock, translation and IRQ settings using consecutive matching reads.
It requests scan set 2 before setting LEDs and repeat rate and resuming
scanning. The controller translates to set 1. Setup records the firmware
translation bit and the response to the scan-set request. An uncertain
parameter transaction or failed activation triggers a reset and self-test.
On the first Setup query, K can re-enable the keyboard port and scanning
once if no scan data or previous LED command was observed. **late=ACK**
confirms the command response. That response alone may trigger IRQ1.
The kernel registers handlers before activating the ports. K probes AUX first,
inhibits it during keyboard commands and restores a responding mouse.
Command replies are polled before the kernel unmasks the input IRQs. Native
set 1 without controller translation is unverified. Without an AT path,
K requests the bounded standard probe. Both modes leave I²C enabled.

Try Enter on the internal keyboard after Setup appears. Open
**Tools → System overview** with Alt+T and the arrow keys, or with a mouse. IRQ1, poll and data show activity
since boot. **key in Setup** indicates a PS/2 make byte after startup.
**port64** shows the most recent controller status byte. No key values
are recorded. **AML region** and **AML attach** identify blocked regions.
Conventional PCI headers aliased by SystemMemory in a trusted MCFG window
use read-only PCI configuration transactions without mapping firmware pages.
For matching Lenovo CB-01 tables only, if the normal firmware mapping is
blocked, namespace loading can suppress the single GZ13 bit update and
treat the unpatched BGNV trap length as zero. No EC memory is mapped by
these fallbacks. Runtime field accesses remain unsupported.
I2C-HID reports the failing AML phase.
Include the last ACPI AML lines with the table name or method if present.
Use the normal boot first. If probing causes a shutdown, use **P** and
external USB input on the next boot. Record the installer version and the
last input message from each boot before changing any disk.

An OVMF/KVM test with a deliberately negative FADT result detected both ports.
The installer received keyboard and pointer input and the text console echoed
eight digits. With i8042 removed, the USB-only guest still reached setup.
[Issue #1858](https://github.com/brianmayclone/anyos/issues/1858) tracks
the separate Lenovo LOQ 16IRH8 retest.

## Graphics on multi-GPU systems

Firmware can leave a working desktop on one GPU while a second adapter is
present. The UEFI display owner identifies the scanout device. It does not
establish which GPU can render or encode video.

| Path | Current evidence | Remaining check |
| --- | --- | --- |
| Intel HD, selected Sandy Bridge, Ivy Bridge and Haswell IDs | The [native driver](../drivers/gpu/intel/native.rs) checks PCI ownership, the active display, DMA translation and graphics memory. It requests Forcewake and reserves GGTT pages for the blitter. The [submission tests](../tests/graphics/intel_bcs.rs) use a register model. | Verify completion and pixel readback for fills and copies on physical adapters. The Bochs VGA boot confirmed CPU fallback only. |
| Intel Gen8/9, selected Broadwell through Comet Lake devices | [Execlists](../drivers/gpu/intel/execlists.rs) submit commands with a private context and page tables. [Model tests](../tests/graphics/intel_blt.md) check completion and recovery. | Verify ownership, submission and pixel readback on physical hardware. Native 3D remains open. |
| Intel Gen11 Ice Lake, selected Iris Plus and UHD IDs | The [enhanced queue](../drivers/gpu/intel/execlists.rs) checks engine fuses, slot ownership and all twelve completion entries. | Validate the actual context status, readback and power release on a physical system. |
| AMD and NVIDIA | The firmware display can remain active. [Device diagnostics](gpu-initialisierung.md) distinguish firmware staging, initialization and encoding. | Confirm each operation on the specific GPU and driver combination. |

After a successful blitter probe, the compositor can fill solid regions
and copy identical halves on unrotated live displays. [RAM framebuffer
tests](../tests/compositor_pixels.rs) check clipping, pitch padding, busy
devices and CPU recovery when acceleration becomes unavailable.

See the [GPU generation matrix](gpu-generations.md) for individual models,
PCI IDs and the scope of each test.

Run `gpuinfo --adapters` to identify the display and render devices. Use
`gpuinfo --gpu 1 --test` with the desired index to test a renderer in a new
process. [Adapter selection](../tests/graphics/routing.md) applies before
the first GPU allocation or submission. Active contexts stay on their GPU.

In the hybrid VM, Bochs owned the display and VirGL rendered on the second
adapter. All 49,152 reference pixels matched. The GL demo switched from a
window to fullscreen and back. [Physical hybrid notebooks](https://github.com/brianmayclone/anyos/issues/1959)
and recovery after device loss still need testing.

Activity Monitor now shows [per-adapter statistics](https://github.com/brianmayclone/anyos/issues/1960).
Select a GPU to see its role, driver build, buffers and available activity
counters. Submission and transfer rates measure driver activity. They do
not determine hardware utilization. Missing engine, memory, encode or
decode counters are marked unavailable.

## Internal touchpad bring-up

The installer and installed kernel use the same HID-over-I²C worker. It loads the validated DSDT, SSDTs and PSDTs into
a uACPI namespace and evaluates the matching device's status, initialization,
current resources and HID descriptor register. Invalid checksums, DSDT and PSDT failures remain fatal.
After selected secondary SSDT evaluation failures, the worker continues
in a restricted mode. It excludes namespace entries created by the failed
table. Earlier writes to existing objects or hardware cannot be undone.
It skips USB4 negotiation, Wi-Fi board discovery and
dynamic battery polling and rechecks touchpad resources after power-up.
Discovery requires one valid HID device on a supported Intel PCI function
on segment and bus zero or an AMD ACPI platform controller.
The worker can enable power resources from its D0 list in order and invoke
the device's D0 power method. It leaves enabled resources powered for the boot.

The native transport recognizes selected Sunrise Point-LP, Comet Lake-LP, Tiger Lake, Alder Lake and
Raptor Lake [Intel LPSS PCI I²C functions](https://github.com/torvalds/linux/blob/master/drivers/mfd/intel-lpss-pci.c)
with a valid firmware-assigned BAR. In K mode the LOQ diagnostic compares
the UEFI PCI I/O observation of 8086:51e8 at 00:15.0 with the early PCI scan.
Unknown means no usable observation reached the kernel. A low DWORD of 4
with a zero high DWORD describes an unassigned 64-bit BAR. K may temporarily restore the original BAR if the typed UEFI handoff
identifies the same device and firmware resource, the live command is zero
and the page passes memory map and PCI checks. The diagnostic boot string
alone cannot authorize a write. The driver reads back both halves before
enabling decode and disables decode before undoing the assignment. It verifies the live device identity
and BAR before mapping registers. With bus mastering disabled, an unclaimed
function can temporarily enable memory decoding and leave D3hot if the
device advertises No_Soft_Reset. The driver rechecks the BAR after wake
and restores its changes when the worker releases the controller. It never
enables bus mastering. For the restored 51e8 at 400 kHz with reset held,
K releases the two functional reset bits while keeping DMA in reset.
It checks the DesignWare identity and idle status before programming
fast-mode counts for the 133 MHz clock. It restores the reset state
before dropping the PCI lease. LPSS and DW diagnostics distinguish mapping, PCI
power, decode and register state. It requires the [DesignWare component ID](https://github.com/torvalds/linux/blob/master/drivers/i2c/busses/i2c-designware-core.h),
a disabled idle controller with programmed standard or fast SCL counts and
no active DMA. It sends a 16-bit register address and repeated START in one
transfer. Timeouts and NACKs abort the operation. A separate polling
limit bounds a stalled transfer even if the timer stops. No address sweep
occurs. As in [Linux i2c-hid](https://github.com/torvalds/linux/blob/master/drivers/hid/i2c-hid/i2c-hid-core.c),
the first read and the power command get a second try, since a sleeping device
may refuse the transfer that wakes it. The reset follows 60 ms after the power
command and has at least a second to complete. An input of length 0xffff is an
interrupt without data, as touchpads of ELAN send them, and is ignored. The
feature that selects the mode of the touchpad may have two bytes,
as on the ELAN models 04F3:300B, 3045 and 313A. An unknown report descriptor is
written to the startup log in lines that begin with `HID descriptor`.

These points also follow Linux:

- Power on and reset get up to four tries. If the touchpad accepts the reset
  but does not confirm it, the start goes on. Except for ELAN, the power
  command is repeated after the reset.
- A refused mode is only logged. Reports for fingers and for buttons are
  switched on as well, if their feature report holds nothing else.
- With a mode report, button 1 is the pad itself, 2 the separate left and 3 the
  separate right button.
- Up to ten contacts are accepted, and a contact that appears twice counts once.
- After 100 ms without a report, a finger counts as lifted.
- The pin of a shared GPIO interrupt is read if it is an input that belongs to
  the system, whatever the firmware set for its interrupts. Unlike Linux, anyOS
  does not change the pin. If it cannot be read, the log shows its register.

If the interrupt stays silent or keeps leading to unusable answers, the driver
polls the touchpad instead. The worker yields between batches of consecutive interrupts.

On Intel LP systems with an ACPI INT34BB controller, the
[GPIO map](../drivers/input/intel_cnl_gpio.rs) covers three firmware resource
windows. [INTC1057](https://github.com/torvalds/linux/blob/v6.16/drivers/pinctrl/intel/pinctrl-alderlake.c)
uses four windows with a distinct pin map. For both controllers the driver
only samples host-owned, preconfigured active-low inputs. INTC1057 virtual
GPIOs and HVCMOS pads are excluded. A notebook's PCI ID alone does not
establish its ACPI GPIO controller or touchpad connection.

Press **T** on the UEFI splash screen to skip the I²C touchpad worker for
one boot. This leaves USB and PS/2 input enabled. Use **V** on a subsequent
boot to look for the candidate PCI address, interrupt or AML discovery
failure in the serial output. A controller ID alone does not
identify a compatible touchpad.

Input can use a dedicated active-low level interrupt or a GPIO pin on Intel
INTC1055 and INT34C5 controllers. The GPIO driver uses firmware-described
register windows and validates pin ownership and routing before enabling the
pin. A dedicated interrupt requires a claim on the first I/O APIC. For an
exclusive GPIO parent all sibling interrupts must also be idle. If firmware
marks the parent as shared, the worker samples the exclusive touchpad input
every 4 ms while idle. It leaves the parent and sibling interrupts untouched.
This requires a host-owned, active-low input with no inversion, routing or
enabled interrupt on that pin. The worker stops if ownership or routing changes.

### AMD notebook input

The [ACPI bus driver](../drivers/input/amd_i2c.h) recognizes AMD0010,
AMDI0010, AMDI0510 and AMDI0019 with a single aligned 4 KiB register window
starting at 0xFEDC2000 through 0xFEDC5000. It checks the bus, address,
speed and interrupt again after the device enters D0.

- A dedicated active-low interrupt uses the I/O APIC. For AMD0030,
  AMDI0030 and AMDI0031, the worker can sample an exclusive level-triggered input at the
  firmware GPIO window starting at 0xFED81500. The active level can be high
  or low and must remain stable across D0. Windows up to 0x300 bytes and
  the 0x400-byte layout use only the local pins below 190, excluding
  control register 63. Remote GPIO pins are unsupported. The worker reads the pin level
  without changing the shared interrupt controller. This is polling.
- AMDI0019 requires the AMD Platform Security Processor to grant each
  transfer. The [platform driver](../drivers/input/amd_platform.rs) uses
  a mailbox on selected Cezanne systems and a doorbell on selected newer
  systems. Missing hardware, denied access or uncertain release stops I/O.
- [Firmware fixtures](../tests/drivers/touchpad_amd.asl) and
  [arbitration tests](../tests/drivers/amd_pad.rs) cover resource changes,
  reserved pins, busy responses and timeouts. They do not prove physical
  PSP communication, motion, clicks or resume. [GPIO interrupt support](https://github.com/brianmayclone/anyos/issues/1863)
  remains open.

Other GPIO families, EmbeddedControl operation regions, LPSS
clock/reset setup and suspend/resume require additional platform support.
Synthetic firmware and register tests cover this path. Physical notebook
coverage is tracked in [issue 22](https://github.com/brianmayclone/anyos/issues/22).

The driver tests in `scripts/ci-x86.sh` compile the firmware fixtures with
ACPICA's iasl. They exercise dynamic addresses, descriptor registers, GPIO
register ownership, power ordering and failed table loads alongside the
DesignWare transfer tests.

To exercise AML discovery in the installer, build a separate kernel with the
`acpi-pad-guest-test` Cargo feature and package it in an installer ISO. Run
the following command on a KVM host with OVMF and iasl available.

```sh
python3 tests/compat/acpi_touchpad.py path/to/test-installer.iso build/touchpad-guest
```

This test injects SSDTs and checks the worker's selected resources, USB input
enumeration and installer startup. The test kernel skips hardware access to the
synthetic endpoints. Installer media for physical notebooks use the default
kernel features.

## Sound on the Lenovo LOQ 16IRH8

| PCI ID | Device | State in anyOS |
|---|---|---|
| 8086:51ca | Intel cAVS controller with an analog ALC257 codec | Served by the [HDA driver](../kernel/src/drivers/audio/hda.rs). 0.5 builds up to 28 December 2026 left it unbound on the notebook. The changes below wait for a test there. |
| 10de:28e0 | GeForce RTX 4060 Laptop GPU (AD107) | Inventory only. The built-in screen hangs on the Intel graphics, so no driver binds. See [NVIDIA](gpu-initialisierung.md#nvidia). |
| 10de:22be | Sound over HDMI of the same card | No driver. It needs a picture on that output first, which only a driver for the card can set up. |

A [Linux report of the same model](https://linux-hardware.org/?probe=4bebc58063)
with the same subsystem ID (17aa:38ad) uses the plain HDA interface, without
the signal processor. Firmware may leave this controller in D3, with memory
decoding off or without an address. The [driver](../drivers/audio/hda_pci.rs)
wakes it, places both register windows above the last address in use and
switches decoding on. A failed start undoes all of it. As in
[Linux](https://github.com/torvalds/linux/blob/v6.12/sound/pci/hda/hda_intel.c),
the link clock stays on during the reset, and the No Snoop bit is cleared so
that the controller does not play outdated memory.

The system log has a line `HDA: 8086:51ca command=... BAR0=...` with the state
the firmware left. A line with the reason follows if the start fails. Check the
speakers, then headphones, then the built-in microphone.

```sh
rustc +stable --edition 2021 --test tests/drivers/hda_pci.rs -o /tmp/hda-pci
/tmp/hda-pci
```

## Lenovo LOQ Intel platform monitors

The [platform driver](../drivers/platform/comet.rs) reads three Intel functions.
It checks the PCI identity and requires a valid first sample before binding.
Device Manager reads the values again when it refreshes the inventory.

| PCI ID | Device Manager value | Hardware check |
|---|---|---|
| 8086:a71d | Intel Processor Thermal (PCI), also available as thermal source 5 | Compare the package temperature at idle, under CPU load and after cooling with an independent reading. The MSR and PCI readings can refer to the same package. |
| 8086:51e0 | ME firmware state and error code | Compare with the state and error fields of HFSTS1 at PCI configuration offset 0x40. |
| 8086:51a4 | SPI configuration lock | Check HSFSTS descriptor validity and lock status against firmware diagnostics. |

The [processor register layout](https://github.com/torvalds/linux/blob/v6.16/drivers/thermal/intel/int340x_thermal/processor_thermal_device_pci.c)
provides absolute degrees Celsius at BAR0 + 0x5978. The driver checks the
temperature target at 0x599c separately. It does not change trip points, issue
ME commands or initiate flash cycles. The CPU temperature syscall prefers
the digital thermal sensor and falls back to the PCI reading. Invalid samples
are omitted. Shared SRAM (51ef) has an inventory name only.

### Raptor Lake PMT discovery on the LOQ

Press `K` on the UEFI splash screen for the notebook diagnostic boot.
For Intel `8086:a77d` on segment and bus zero, look for `[PMT]` in the
kernel log. Record the endpoint GUIDs, capability revisions, BAR indices and
byte counts after a cold boot. A zero count means all entries were inactive
or excluded. A discovery failure discards the entire list. The UEFI serial
log gives the reason when the firmware exposed a matching device.
The normal boot path skips this diagnostic.

The loader reads discovery headers through EFI PCI I/O and checks BAR
lengths from firmware resource descriptors. It follows the Raptor Lake
[table offset quirk](https://github.com/torvalds/linux/blob/v6.14/drivers/platform/x86/intel/vsec.c#L413-L441)
and [early-client BAR addressing](https://github.com/torvalds/linux/blob/v6.14/drivers/platform/x86/intel/pmt/class.c#L195-L248).
It excludes [overlapping fixed entries](https://github.com/torvalds/linux/blob/v6.14/drivers/platform/x86/intel/pmt/telemetry.c#L47-L91).
The handoff holds up to 32 endpoint descriptions. No sample windows are read
or exposed. The PMT device remains unbound until documented layouts and units
can be matched to the physical GUIDs. The separate a71d temperature driver
operates independently.

Run these register models on the host. Physical LOQ validation is pending.
On the notebook, record the build revision, PCI IDs, bound drivers and readings
after cold boot and a second inventory refresh. Check that an inaccessible
device shows no sensor value.

```sh
rustc +stable --edition 2021 --test tests/drivers/intel_pmt.rs -o /tmp/intel-pmt
/tmp/intel-pmt
rustc +stable --edition 2021 --test drivers/platform/intel_dts.rs -o /tmp/intel-dts
/tmp/intel-dts
rustc +stable --edition 2021 --test --cfg 'target_os="none"' \
  -Aexplicit_builtin_cfgs_in_flags tests/drivers/intel_platform.rs -o /tmp/intel-platform
/tmp/intel-platform
```
