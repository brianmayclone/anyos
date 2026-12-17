# x86-64 notebook bring-up

[Issue #19](https://github.com/brianmayclone/anyos/issues/19) tracks the baseline.
No physical notebook has been validated in this round. A model name or PCI match
alone is insufficient to predict whether a given installation will work.

| Area | Available path | Test evidence and limits |
| --- | --- | --- |
| Display | Intel, AMD and NVIDIA can retain the firmware's linear 32-bit GOP/VBE mode. On hybrid systems use the GOP owner or a single unambiguous display. | Fixture tests cover padded rows and a framebuffer above 4 GiB. Intel uses CPU rendering at the original resolution. No panel power, mode switching, external monitor or acceleration claims. |
| Ethernet | Existing e1000, Intel igc and Realtek RTL8168/RTL8125 families. USB CDC-ECM now follows the communications interface's Union descriptor, selects the data alternate setting and polls xHCI bulk IN asynchronously. | Synthetic composite and truncated descriptors tested. Needs physical DHCP, sustained RX/TX and reconnection tests. One primary NIC. ECM needs the first selected USB configuration, a valid MAC string and a directly connected adapter. RNDIS, NCM and proprietary USB protocols are separate. |
| Wireless | Run `wifi firmware` to check the Intel API 46 and 77 files. Run `wifi selftest` for offline protocol tests. | Four installed images pass structural checks. The [AX200 and AC 9260 preflight](intel-wlan.md) checks device identity and firmware layout before transport setup. No signature, board matching, loading, scanning or association verified. No production radio transport yet. See [#23](https://github.com/brianmayclone/anyos/issues/23). |
| USB input | Boot keyboards and mice, descriptor-based report pointers and first-finger touchpads over interrupt IN. xHCI retains one DMA buffer per endpoint while a device is idle. | Virtual root-port keyboard, mouse reconnect and report-protocol tablet exercised. HID fixtures cover signed movement, absolute limits, click, lift and truncated input. No downstream xHCI hubs, gestures or vendor mode switching. |
| Internal pointing device | PS/2-compatible firmware mode if provided, including four-byte IntelliMouse and Explorer wheel decoding. | Explorer side-button bits tested. A narrow ACPI and DesignWare path for internal I²C-HID devices is described below. No internal touchpad has been physically tested. See [#22](https://github.com/brianmayclone/anyos/issues/22). |

## Reproduce

From the repository root, use a temporary working directory for logs and test binaries.

```sh
out=$(mktemp -d)
rustc +stable --edition 2021 --test tests/drivers/notebook.rs -o "$out/notebook" && "$out/notebook" >"$out/notebook.log" 2>&1
rustc +stable --edition 2021 --test tests/graphics/amd.rs -o "$out/display" && "$out/display" >"$out/display.log" 2>&1
python3 -B tests/drivers/xhci.py --disk build/anyos.img --log "$out/serial.log" >"$out/usb.log" 2>&1
```

The USB test needs a fresh UEFI image, OVMF, KVM and QEMU. It uses snapshot
mode and no network. Serial markers confirm interrupt report delivery to
the HID layer. Check actual cursor movement and key events separately.

On physical machines record the model generation, controller and device
families, boot mode, firmware display size and pitch. Test cold boot, edges
of the screen, click and drag, lift and recontact, unplug while idle and
suspend/resume. For Ethernet test DHCP, local bidirectional transfers,
idle and cable reconnection. Keep identifiers, credentials and raw logs private.

The [xHCI scheduling reference](https://github.com/torvalds/linux/blob/master/drivers/usb/host/xhci-mem.c)
covers interval conversions. [CDC request definitions](https://github.com/torvalds/linux/blob/master/include/uapi/linux/usb/cdc.h)
describe Ethernet filter bits. The [Intel firmware format](https://github.com/torvalds/linux/blob/master/drivers/net/wireless/intel/iwlwifi/fw/file.h)
defines the TLV header and section types used by the offline check.

## Internal touchpad bring-up

The boot path accepts one statically described HID-over-I²C device under a
root PCI bridge on segment and bus zero. It checks the DSDT checksum, package
boundaries, enabled status, _ADR, HID-compatible ID, controller path and the
GUID-specific descriptor-register branch of _DSM. It rejects dynamic status,
power dependencies, shared lines, missing controller resources and ambiguous
alternatives. The DSDT must fit the 256 KiB ACPI mapping window below 4 GiB.
This parser handles a limited AML grammar. SSDT extensions and general AML
execution remain open. See [Microsoft's HID over I²C ACPI requirements](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/plug-and-play-support-and-power-management).

The native transport targets the [Intel Sunrise Point-LP PCI I²C functions](https://github.com/torvalds/linux/blob/master/drivers/mfd/intel-lpss-pci.c)
with memory decoding already enabled. It requires the [DesignWare component ID](https://github.com/torvalds/linux/blob/master/drivers/i2c/busses/i2c-designware-core.h),
a disabled idle controller with programmed standard or fast SCL counts and
no active DMA. It sends a 16-bit register address and repeated START in one
transfer. Timeouts and NACKs abort the operation. No address sweep occurs.

Only an exclusive active-low level interrupt on an unused non-ISA pin of the
first I/O APIC is accepted. A dedicated worker waits for interrupt-driven
reset completion, reads the report descriptor and handles input. The handler
masks its own line and publishes work. The worker performs the transfer before
unmasking. A failed transfer leaves the line masked. A reserved vector and
one MMIO mapping remain allocated until reboot. The common GPIO interrupt
route, power transitions, LPSS clock/reset setup and gesture support remain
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
