// Touchpad of tests/drivers/i2c_pad.py on a QEMU q35 machine.
// Compile with iasl -p build/pad tests/drivers/touchpad_ssdt.asl and pass
// it to QEMU as -acpitable file=build/pad.aml. The interrupt is the one of
// PCI slot 0x15, pin A. QEMU sends the interrupt of a passed device to the old
// controller until its route is off. Use the monitor while the kernel starts:
//     o /4 0xcf8 0x8000f868
//     o /1 0xcfd 0x80
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PADSSDT", 1)
{
    External (\_SB.PCI0, DeviceObj)
    Scope (\_SB.PCI0) {
        Device (I2C0) {
            Name (_ADR, 0x00150000)
            Device (TPAD) {
                Name (_HID, "TEST0001")
                Name (_CID, EisaId ("PNP0C50"))
                Name (_STA, 0x0F)
                Name (_CRS, ResourceTemplate () {
                    I2cSerialBusV2 (0x002C, ControllerInitiated, 400000,
                        AddressingMode7Bit, "\\_SB.PCI0.I2C0", 0, ResourceConsumer, , Exclusive)
                    Interrupt (ResourceConsumer, Level, ActiveLow, Exclusive) { 0x15 }
                })
                Method (_DSM, 4, Serialized) {
                    If (LEqual (Arg0, ToUUID ("3CDFF6F7-4267-4555-AD05-B30A3D8938DE"))) {
                        If (LEqual (Arg2, One)) { Return (0x20) }
                    }
                    Return (Buffer (One) { 0 })
                }
            }
        }
    }
}
