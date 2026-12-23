// QEMU SSDT for tests/drivers/i2c_pad.py: a touchpad whose interrupt goes to a
// pin controller that anyOS has no pin table for (Skylake), so it is polled.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PADPOLL", 1)
{
    External (\_SB.PCI0, DeviceObj)
    Scope (\_SB.PCI0) {
        Device (GPI9) {
            Name (_HID, "INT344B")
            Name (_CRS, ResourceTemplate () {
                Memory32Fixed (ReadWrite, 0xFDAF0000, 0x00010000)
                Memory32Fixed (ReadWrite, 0xFDAE0000, 0x00010000)
                Memory32Fixed (ReadWrite, 0xFDAC0000, 0x00010000)
                Interrupt (ResourceConsumer, Level, ActiveLow, Shared) { 14 }
            })
        }
        Device (I2C9) {
            Name (_ADR, 0x00150000)
            Device (TPAD) {
                Name (_HID, "TEST0001")
                Name (_CID, EisaId ("PNP0C50"))
                Name (_CRS, ResourceTemplate () {
                    I2cSerialBusV2 (0x002C, ControllerInitiated, 400000, AddressingMode7Bit,
                        "\\_SB.PCI0.I2C9", 0, ResourceConsumer, , Exclusive)
                    GpioInt (Level, ActiveLow, Exclusive, PullDefault, 0,
                        "\\_SB.PCI0.GPI9", 0, ResourceConsumer) { 85 }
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
