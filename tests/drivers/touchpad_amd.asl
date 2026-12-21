DefinitionBlock ("", "SSDT", 2, "ANYOS", "AMDPAD", 1)
{
    External (\_SB.DMOD, IntObj)
    Scope (\_SB) {
        Device (I2CA) {
            Name (_HID, "AMDI0010")
            Name (_CRS, ResourceTemplate () {
                Memory32Fixed (ReadWrite, 0xFEDC3000, 0x1000)
                Interrupt (ResourceConsumer, Level, ActiveHigh, Shared) { 0x20 }
            })
            Device (TPAD) {
                Name (_HID, "TEST0002")
                Name (_CID, "PNP0C50")
                Name (RTPL, ResourceTemplate () {
                    I2cSerialBusV2 (0x2C, ControllerInitiated, 400000,
                        AddressingMode7Bit, "\\_SB.I2CA", 0, ResourceConsumer, IDSC, Exclusive)
                    Interrupt (ResourceConsumer, Level, ActiveLow, Exclusive) { 0x19 }
                })
                CreateWordField (RTPL, IDSC._ADR, SADD)
                Method (_CRS, 0, Serialized) { Return (RTPL) }
                Method (_PS0, 0, Serialized) {
                    If (LEqual (\_SB.DMOD, Zero)) { Store (0x2D, SADD) }
                }
                Method (_DSM, 4, Serialized) {
                    If (LEqual (Arg2, One)) { Return (0x1234) }
                    Return (Buffer (One) { 0 })
                }
            }
        }
    }
}
