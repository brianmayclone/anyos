// Two controllers with five devices: a touchpad without a descriptor, a
// touchscreen for fast mode plus with a reset pin, a sensor hub, a device with
// an unsupported dependency and one whose power fails.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "SEVERAL", 1)
{
    External (\_SB.PWON, FieldUnitObj)
    External (\_SB.PCI0, DeviceObj)
    External (\_SB.PCI0.I2C0, DeviceObj)
    External (\_SB.PCI0.GPIO, DeviceObj)
    Scope (\_SB) {
        Device (PEPD) { Name (_HID, "TEST0007") }
        Name (NPS0, Zero)
        Name (NULL, Zero)
    }
    Scope (\_SB.PCI0) {
        Device (I2C1) {
            Name (_ADR, 0x00150001)
            Method (_PS0, 0, Serialized) { Increment (\_SB.NPS0) }
            Method (_PS3, 0, Serialized) { Noop }
            Device (TPNL) {
                Name (_HID, "TEST0003")
                Name (_CID, "PNP0C50")
                Name (_CRS, ResourceTemplate () {
                    I2cSerialBusV2 (0x10, ControllerInitiated, 1000000,
                        AddressingMode7Bit, "\\_SB.PCI0.I2C1", 0, ResourceConsumer, , Exclusive)
                    GpioIo (Exclusive, PullDefault, 0, 0, IoRestrictionOutputOnly,
                        "\\_SB.PCI0.GPIO", 0, ResourceConsumer, , ) { 7 }
                    GpioInt (Edge, ActiveLow, Exclusive, PullDefault, 0,
                        "\\_SB.PCI0.GPIO", 0, ResourceConsumer, , ) { 33 }
                })
                Method (_DSM, 4, Serialized) { Return (One) }
            }
            Device (SENS) {
                Name (_HID, "TEST0004")
                Name (_CID, "PNP0C50")
                Name (_DEP, Package () { \_SB.PCI0.I2C1 })
                Name (_CRS, ResourceTemplate () {
                    I2cSerialBusV2 (0x28, ControllerInitiated, 100000,
                        AddressingMode7Bit, "\\_SB.PCI0.I2C1", 0, ResourceConsumer, , Exclusive)
                    Interrupt (ResourceConsumer, Level, ActiveLow, Exclusive) { 0x21 }
                })
                // One start of the shared controller, not one for each device
                Method (_DSM, 4, Serialized) { Return (Add (0x20, \_SB.NPS0)) }
            }
            Device (DEPS) {
                Name (_HID, "TEST0008")
                Name (_CID, "PNP0C50")
                Name (_CRS, ResourceTemplate () {
                    I2cSerialBusV2 (0x2a, ControllerInitiated, 400000,
                        AddressingMode7Bit, "\\_SB.PCI0.I2C1", 0, ResourceConsumer, , Exclusive)
                    Interrupt (ResourceConsumer, Level, ActiveLow, Exclusive) { 0x24 }
                })
                Name (_DEP, Package () { \_SB.PEPD })
                Method (_PS0, 0, Serialized) { Store (0x40, \_SB.PWON) }
                Method (_PS3, 0, Serialized) { Noop }
                Method (_DSM, 4, Serialized) { Return (One) }
            }
            Device (DEAD) {
                Name (_HID, "TEST0005")
                Name (_CID, "PNP0C50")
                Name (_CRS, ResourceTemplate () {
                    I2cSerialBusV2 (0x29, ControllerInitiated, 400000,
                        AddressingMode7Bit, "\\_SB.PCI0.I2C1", 0, ResourceConsumer, , Exclusive)
                    Interrupt (ResourceConsumer, Level, ActiveLow, Exclusive) { 0x22 }
                })
                Method (_PS0, 0, Serialized) { Divide (One, \_SB.NULL, , \_SB.NPS0) }
                Method (_PS3, 0, Serialized) { Noop }
                Method (_DSM, 4, Serialized) { Return (One) }
            }
        }
    }
    Scope (\_SB.PCI0.I2C0) {
        Device (MUTE) {
            Name (_HID, "TEST0006")
            Name (_CID, "PNP0C50")
            Name (_CRS, ResourceTemplate () {
                I2cSerialBusV2 (0x15, ControllerInitiated, 400000,
                    AddressingMode7Bit, "\\_SB.PCI0.I2C0", 0, ResourceConsumer, , Exclusive)
                Interrupt (ResourceConsumer, Level, ActiveLow, Exclusive) { 0x23 }
            })
            Method (_DSM, 4, Serialized) { Return (Buffer (One) { 0 }) }
        }
    }
}
