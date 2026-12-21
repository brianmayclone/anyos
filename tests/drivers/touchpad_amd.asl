DefinitionBlock ("", "SSDT", 2, "ANYOS", "AMDPAD", 1)
{
    External (\_SB.DMOD, IntObj)
    Scope (\_SB) {
        Device (AGPO) {
            Name (_HID, "AMDI0030")
            Name (GINI, Zero)
            Method (_INI, 0, Serialized) { Store (One, GINI) }
            Method (_PS0, 0, Serialized) {
                If (LNot (GINI)) { Store (Ones, GINI) }
            }
            Method (_STA, 0, Serialized) {
                If (LEqual (GINI, Ones)) { Return (Zero) }
                Return (0x0F)
            }
            Name (_CRS, ResourceTemplate () {
                Memory32Fixed (ReadWrite, 0xFED81500, 0x300)
                Interrupt (ResourceConsumer, Level, ActiveLow, Shared) { 0x07 }
            })
        }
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
                Name (RGPO, ResourceTemplate () {
                    I2cSerialBusV2 (0x2C, ControllerInitiated, 400000,
                        AddressingMode7Bit, "\\_SB.I2CA", 0, ResourceConsumer, , Exclusive)
                    GpioInt (Level, ActiveLow, Exclusive, PullDefault, 0,
                        "\\_SB.AGPO", 0, ResourceConsumer, , ) { 67 }
                })
                Name (RHI0, ResourceTemplate () {
                    I2cSerialBusV2 (0x2C, ControllerInitiated, 400000,
                        AddressingMode7Bit, "\\_SB.I2CA", 0, ResourceConsumer, , Exclusive)
                    GpioInt (Level, ActiveHigh, Exclusive, PullDefault, 0,
                        "\\_SB.AGPO", 0, ResourceConsumer, , ) { 67 }
                })
                Name (POLR, Zero)
                Method (_CRS, 0, Serialized) {
                    If (LEqual (\_SB.DMOD, Ones)) {
                        If (LEqual (POLR, One)) { Return (RHI0) }
                        Return (RGPO)
                    }
                    Return (RTPL)
                }
                Method (_PS0, 0, Serialized) {
                    If (LEqual (POLR, Ones)) { Store (One, POLR) }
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
