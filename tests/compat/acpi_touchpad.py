#!/usr/bin/env python3
"""Boot an acpi-pad-guest-test installer with synthesized ACPI tables (KVM/OVMF).

The test-only kernel build executes AML discovery but never binds the synthetic
controller's MMIO or interrupts. The VM has no installation target.
"""

import argparse
from pathlib import Path
import shutil
import socket
import subprocess
import time


BRIDGE = r'''
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PADBRDGE", 1)
{
    Scope (\_SB) {
        Name (PDMO, MODE_VALUE)
        Device (PD00) {
            Name (_HID, EisaId ("PNP0A08"))
            Name (_BBN, Zero)
            Name (_SEG, Zero)
            Device (IB00) {
                Method (_ADR, 0, NotSerialized) { Return (0x001D0007) }
                Name (_STA, 0x0F)
                Name (PWON, Zero)
                Method (_PS0, 0, Serialized) { Store (One, PWON) }
            }
            Device (GP00) {
                Name (_HID, "INTC1055")
                Name (_STA, 0x0F)
                Name (_CRS, ResourceTemplate () {
                    Memory32Fixed (ReadWrite, 0xFD6E0000, 0x10000)
                    Memory32Fixed (ReadWrite, 0xFD6D0000, 0x10000)
                    Memory32Fixed (ReadWrite, 0xFD6B0000, 0x10000)
                    Memory32Fixed (ReadWrite, 0xFD6A0000, 0x10000)
                    Interrupt (ResourceConsumer, Level, ActiveLow, Shared) { 30 }
                })
            }
        }
    }
}
'''

PAD = r'''
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PADCHILD", 1)
{
    External (\_SB.PD00.IB00, DeviceObj)
    External (\_SB.PD00.IB00.PWON, IntObj)
    External (\_SB.PDMO, IntObj)
    Scope (\_SB.PD00.IB00) {
        Device (TP00) {
            Name (_HID, "TEST0001")
            Method (_CID, 0, NotSerialized) { Return (Package () { "PNP0C50" }) }
            Name (BADR, Zero)
            Name (HREG, Zero)
            Method (_INI, 0, NotSerialized) {
                If (\_SB.PDMO) {
                    Store (0x2C, BADR)
                    Store (0x1234, HREG)
                } Else {
                    Store (0x2D, BADR)
                    Store (0x4321, HREG)
                }
            }
            Method (_STA, 0, NotSerialized) { Return (0x0F) }
            Name (RGP0, ResourceTemplate () {
                I2cSerialBusV2 (0x0, ControllerInitiated, 400000,
                    AddressingMode7Bit, "\\_SB.PD00.IB00", 0, ResourceConsumer, IDSC, Exclusive)
                GpioInt (Level, ActiveLow, Exclusive, PullDefault, 0,
                    "\\_SB.PD00.GP00", 0, ResourceConsumer, , ) { 32 }
            })
            CreateWordField (RGP0, IDSC._ADR, GPA0)
            Name (RIR0, ResourceTemplate () {
                I2cSerialBusV2 (0x0, ControllerInitiated, 400000,
                    AddressingMode7Bit, "\\_SB.PD00.IB00", 0, ResourceConsumer, IDR1, Exclusive)
                Interrupt (ResourceConsumer, Level, ActiveLow, Exclusive) { 21 }
            })
            CreateWordField (RIR0, IDR1._ADR, IRA0)
            Method (_CRS, 0, Serialized) {
                If (\_SB.PDMO) {
                    Store (BADR, GPA0)
                    Return (RGP0)
                }
                Store (BADR, IRA0)
                Return (RIR0)
            }
            Method (_PS0, 0, Serialized) {
                // The parent bus must be powered before the touchpad.
                If (LNot (\_SB.PD00.IB00.PWON)) {
                    Divide (One, Zero, Local0, Local1)
                }
            }
            Method (_DSM, 4, Serialized) {
                If (LEqual (Arg0, ToUUID ("3CDFF6F7-4267-4555-AD05-B30A3D8938DE"))) {
                    If (LEqual (Arg2, One)) { Return (HREG) }
                }
                Return (Buffer (One) { 0 })
            }
        }
    }
}
'''


def tables(out, iasl, gpio, power_fail=False, shared=True):
    bridge = BRIDGE.replace("MODE_VALUE", "One" if gpio else "Zero")
    if not shared:
        bridge = bridge.replace("ActiveLow, Shared) { 30 }", "ActiveLow, Exclusive) { 30 }")
    compiled = []
    for name, content in [
        ("bridge", bridge),
        ("pad", PAD.replace(r"LNot (\_SB.PD00.IB00.PWON)", "One") if power_fail else PAD),
    ]:
        source = out / (name + ".asl")
        source.write_text(content)
        result = subprocess.run([iasl, "-p", str(out / name), str(source)],
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        (out / (name + "-iasl.log")).write_text(result.stdout)
        result.check_returncode()
        compiled.append(out / (name + ".aml"))
    return compiled


def boot(iso, out, firmware, iasl, gpio, skip=False, power_fail=False, shared=True):
    out.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(firmware / "OVMF_VARS_4M.fd", out / "vars.fd")
    serial = out / "serial.log"
    serial.write_bytes(b"")
    cmd = [
        "qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "4",
        "-m", "4096", "-display", "none", "-vga", "std", "-nic", "none",
        "-no-reboot", "-serial", "file:serial.log", "-monitor", "unix:mon,server=on,wait=off",
        "-drive", f"if=pflash,format=raw,readonly=on,file={firmware / 'OVMF_CODE_4M.fd'}",
        "-drive", "if=pflash,format=raw,file=vars.fd",
        "-drive", f"if=none,id=stick,format=raw,snapshot=on,file={iso}",
        "-device", "qemu-xhci", "-device", "usb-storage,drive=stick,bootindex=1",
        "-device", "usb-kbd", "-device", "usb-mouse",
    ]
    for table in tables(out, iasl, gpio, power_fail, shared):
        cmd.extend(["-acpitable", f"file={table}"])

    candidate = (
        b"I2C-HID: PCI 00:1d.7 address=0x2c descriptor=0x1234 hz=400000"
        if gpio else b"I2C-HID: PCI 00:1d.7 address=0x2d descriptor=0x4321 hz=400000"
    )
    interrupt = (
        b"I2C-HID: GPIO pin 32 parent GSI 30 shared=" + (b"true" if shared else b"false")
        if gpio else b"I2C-HID: interrupt GSI 21"
    )
    complete = b"I2C-HID: synthetic AML discovery complete"
    ready = b"installer: ui ready"
    usb = (b"[USB-HID] registered Keyboard", b"[USB-HID] registered Mouse")
    with (out / "qemu.log").open("wb") as log, socket.socket(socket.AF_UNIX) as monitor:
        vm = subprocess.Popen(cmd, cwd=out, stdout=log, stderr=subprocess.STDOUT)
        try:
            deadline = time.monotonic() + 60
            sent = False
            while time.monotonic() < deadline:
                if vm.poll() is not None:
                    raise RuntimeError(f"{out.name}: VM terminated")
                data = serial.read_bytes()
                assert b"Thread Crash Report" not in data and b"KERNEL PANIC" not in data, serial
                if not sent and b"[UEFI] Framebuffer:" in data:
                    monitor.settimeout(4)
                    monitor.connect(str(out / "mon"))
                    time.sleep(0.5)
                    monitor.sendall(b"sendkey t\n" if skip else b"sendkey v\n")
                    sent = True
                if sent and ready in data and all(m in data for m in usb):
                    root = data.find(b"ACPI: RSDP found, XSDT")
                    madt = data.find(b"ACPI: MADT found at phys")
                    assert 0 <= root < madt, serial
                    if skip and b"I2C touchpad skipped" in data:
                        assert complete not in data and candidate not in data, serial
                        break
                    if power_fail and b"I2C-HID: AML discovery failed" in data:
                        assert b"attempted to divide by zero" in data, serial
                        assert candidate not in data and interrupt not in data, serial
                        break
                    if not skip and not power_fail and complete in data:
                        assert candidate in data and interrupt in data, serial
                        break
                time.sleep(0.1)
            else:
                raise TimeoutError(serial)
            print(out.name, "OK", flush=True)
        finally:
            if vm.poll() is None:
                vm.terminate()
            vm.wait(timeout=10)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--firmware", type=Path, default=Path("/usr/share/OVMF"))
    parser.add_argument("--iasl", default="iasl")
    args = parser.parse_args()
    boot(args.iso.resolve(), args.output.resolve() / "gpio-exclusive",
         args.firmware.resolve(), args.iasl, True, shared=False)
    for name, gpio, skip, power_fail in [
        ("gpio", True, False, False),
        ("direct", False, False, False),
        ("power-fail", True, False, True),
        ("nopad", True, True, False),
    ]:
        boot(args.iso.resolve(), args.output.resolve() / name,
             args.firmware.resolve(), args.iasl, gpio, skip, power_fail)
