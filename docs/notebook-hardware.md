# x86-64 notebook bring-up

[Issue #19](https://github.com/brianmayclone/anyos/issues/19) tracks the baseline.
No physical notebook has been validated in this round. A model name or PCI match
alone is insufficient to predict whether a given installation will work.

| Area | Available path | Test evidence and limits |
| --- | --- | --- |
| Display | Intel, AMD and NVIDIA can retain the firmware's linear 32-bit GOP/VBE mode. On hybrid systems use the GOP owner or a single unambiguous display. | Fixture tests cover padded rows and a framebuffer above 4 GiB. Intel uses CPU rendering at the original resolution. No panel power, mode switching, external monitor or acceleration claims. |
| Ethernet | Existing e1000, Intel igc and Realtek RTL8168/RTL8125 families. USB CDC-ECM now follows the communications interface's Union descriptor, selects the data alternate setting and polls xHCI bulk IN asynchronously. | Synthetic composite and truncated descriptors tested. Needs physical DHCP, sustained RX/TX and reconnection tests. One primary NIC. ECM needs the first selected USB configuration, a valid MAC string and a directly connected adapter. CDC NCM has a separate NTB16 path tested with emulated DHCP and unplug on OHCI and xHCI. RNDIS and proprietary USB protocols remain separate. |
| Wireless | [Intel WLAN preflight](intel-wlan.md) covers AX200, AC 9260, AX210 and AX211. The driver reads the live hardware radio switch and checks the matching firmware image against its packaged digest and layout. | All four firmware packages have offline checks. Run `wifi firmware` and `wifi selftest`. Radio operation, scanning and association remain unavailable. See [#23](https://github.com/brianmayclone/anyos/issues/23). |
| USB input | Boot keyboards and mice, six-key and selected NKRO bitmap report keyboards with optional report ID, report-protocol pointers, tablets and precision touchpads. On xHCI, compatible touchpads can switch from mouse emulation to multi-contact reporting. | Synthetic numbered keyboards with both layouts opened Terminal and detached on xHCI. A synthetic dual-mode device moved the guest cursor and detached cleanly. Host tests cover stationary clicks, drag, lift, palm filtering and two-finger scrolling. Downstream xHCI hubs, vendor protocols and physical touchpads remain unverified. |
| Internal pointing device | PS/2-compatible firmware mode if provided, including four-byte IntelliMouse and Explorer wheel decoding. | Explorer side-button bits tested. A narrow ACPI and DesignWare path for internal I²C-HID devices is described below. No internal touchpad has been physically tested. See [#22](https://github.com/brianmayclone/anyos/issues/22). |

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

## Internal touchpad bring-up

The boot path accepts one statically described HID-over-I²C device under a
root PCI bridge on segment and bus zero. It checks the DSDT checksum, package
boundaries, enabled status, _ADR, HID-compatible ID, controller path and the
GUID-specific descriptor-register branch of _DSM. It rejects dynamic status,
power dependencies, shared lines, missing controller resources and ambiguous
alternatives. The DSDT must fit the 256 KiB ACPI mapping window below 4 GiB.
This parser handles a limited AML grammar. SSDT extensions and general AML
execution remain open. See [Microsoft's HID over I²C ACPI requirements](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/plug-and-play-support-and-power-management).

The native transport recognizes selected Sunrise Point-LP, Alder Lake and
Raptor Lake [Intel LPSS PCI I²C functions](https://github.com/torvalds/linux/blob/master/drivers/mfd/intel-lpss-pci.c)
with memory decoding already enabled. It requires the [DesignWare component ID](https://github.com/torvalds/linux/blob/master/drivers/i2c/busses/i2c-designware-core.h),
a disabled idle controller with programmed standard or fast SCL counts and
no active DMA. It sends a 16-bit register address and repeated START in one
transfer. Timeouts and NACKs abort the operation. A separate polling
limit bounds a stalled transfer even if the timer stops. No address sweep
occurs. The worker yields between batches of consecutive interrupts.

Press **T** on the UEFI splash screen to skip the I²C touchpad worker for
one boot. This leaves USB and PS/2 input enabled. Use **V** on a subsequent
boot to look for the candidate PCI address, interrupt or a missing static
ACPI description in the serial output. A controller ID alone does not
identify a compatible touchpad.

Only an exclusive active-low level interrupt on an unused non-ISA pin of the
first I/O APIC is accepted. A dedicated worker waits for interrupt-driven
reset completion, reads the report descriptor and handles input. The handler
masks its own line and publishes work. The worker performs the transfer before
unmasking. A failed transfer leaves the line masked. A reserved vector and
one MMIO mapping remain allocated until reboot. The common GPIO interrupt
route, power transitions, LPSS clock/reset setup and pinch gestures remain
open. A GPIO pin must never be treated as an I/O APIC interrupt number.

Use ACPICA's iasl to compile the synthetic firmware fixture. The tests exercise
the static parser and a register model for transfer ordering, busy hardware,
NACK and timeout. They do not execute the interrupt handler on a real device.

```sh
out=$(mktemp -d)
iasl -p "$out/touchpad" tests/drivers/touchpad.asl >"$out/iasl.log" 2>&1
rustc +stable --edition 2021 --test tests/drivers/i2c_hid.rs -o "$out/i2c"
TOUCHPAD_AML="$out/touchpad.aml" "$out/i2c" >"$out/i2c.log" 2>&1
```
