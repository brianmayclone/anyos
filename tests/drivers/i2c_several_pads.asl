// QEMU SSDT for tests/drivers/i2c_several.py: two controllers. The first has a
// device that never answers and a touchpad with an interrupt, the second a
// touchpad whose pin belongs to an unknown pin controller, so it is polled.
// With AMD both use dedicated interrupt lines and fixed register windows.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PADS", 1)
{
    External (\_SB.PCI0, DeviceObj)
    Scope (\_SB.PCI0) {
        Device (GPI9) { Name (_HID, "TEST0009") }
        Device (I2C8) {
#ifdef AMD
            Name (_HID, "AMDI0010")
            Name (_CRS, ResourceTemplate () {
                Memory32Fixed (ReadWrite, 0xFEDC3000, 0x1000)
            })
#else
            Name (_ADR, 0x00150000)
#endif
            Device (MUTE) {
                Name (_HID, "TEST0002")
                Name (_CID, EisaId ("PNP0C50"))
                Name (_CRS, ResourceTemplate () {
                    I2cSerialBusV2 (0x0015, ControllerInitiated, 400000, AddressingMode7Bit,
                        "\\_SB.PCI0.I2C8", 0, ResourceConsumer, , Exclusive)
                    Interrupt (ResourceConsumer, Level, ActiveLow, Exclusive) { 0x17 }
                })
                Method (_DSM, 4, Serialized) { Return (0x20) }
            }
            Device (TPAD) {
#ifdef ELAN_OWN
                Name (_HID, "ELAN0633")
#else
                Name (_HID, "TEST0001")
                Name (_CID, EisaId ("PNP0C50"))
#endif
                Name (_CRS, ResourceTemplate () {
                    I2cSerialBusV2 (0x002C, ControllerInitiated, 400000, AddressingMode7Bit,
                        "\\_SB.PCI0.I2C8", 0, ResourceConsumer, , Exclusive)
                    Interrupt (ResourceConsumer, Level, ActiveLow, Exclusive) { 0x15 }
                })
                Method (_DSM, 4, Serialized) { Return (0x20) }
            }
        }
        Device (I2C9) {
#ifdef AMD
#ifdef NO_PSP
            Name (_HID, "AMDI0019")
#else
            Name (_HID, "AMDI0010")
#endif
            Name (_CRS, ResourceTemplate () {
                Memory32Fixed (ReadWrite, 0xFEDC4000, 0x1000)
            })
#else
#ifdef SKYLAKE
            Name (_ADR, 0x00150001)
#else
            Name (_ADR, 0x00160000)
#endif
#endif
            Device (TPAD) {
#ifdef ELAN_OWN
                Name (_HID, "ELAN0634")
#else
                Name (_HID, "TEST0003")
                Name (_CID, EisaId ("PNP0C50"))
#endif
                Name (_CRS, ResourceTemplate () {
                    I2cSerialBusV2 (0x002C, ControllerInitiated, 1000000, AddressingMode7Bit,
                        "\\_SB.PCI0.I2C9", 0, ResourceConsumer, , Exclusive)
#ifdef AMD
                    Interrupt (ResourceConsumer, Level, ActiveLow, Exclusive) { 0x16 }
#else
                    GpioInt (Edge, ActiveLow, Exclusive, PullDefault, 0,
                        "\\_SB.PCI0.GPI9", 0, ResourceConsumer) { 85 }
#endif
                })
                Method (_DSM, 4, Serialized) { Return (0x20) }
            }
        }
    }
}
