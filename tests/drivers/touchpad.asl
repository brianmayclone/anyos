// Compile with iasl -p /tmp/touchpad tests/drivers/touchpad.asl
DefinitionBlock ("", "DSDT", 2, "ANYOS", "PADTEST", 1)
{
    Scope (\_SB) {
        Device (PCI0) {
            Name (_HID, EisaId ("PNP0A08"))
            Name (_BBN, Zero)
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
                            If (LEqual (Arg2, One)) { Return (0x1234) }
                        }
                        Return (Buffer (One) { 0 })
                    }
                }
            }
        }
    }
}
