// Touchpads of ELAN with and without HID, and two that are not for the driver.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PADELAN", 1)
{
    External (\_SB.PCI0.I2C0, DeviceObj)
    Scope (\_SB.PCI0.I2C0) {
        Method (RSRC, 1, Serialized) {
            Name (BUF0, ResourceTemplate () {
                I2cSerialBusV2 (0x15, ControllerInitiated, 400000, AddressingMode7Bit,
                    "\\_SB.PCI0.I2C0", 0, ResourceConsumer, BUS0, Exclusive)
                Interrupt (ResourceConsumer, Level, ActiveLow, Exclusive) { 0x21 }
            })
            CreateWordField (BUF0, BUS0._ADR, ADDR)
            Store (Arg0, ADDR)
            Return (BUF0)
        }
        Device (PAD0) { // no _DSM
            Name (_HID, "ELAN0633")
            Method (_CRS, 0, Serialized) { Return (RSRC (0x15)) }
        }
        Device (PAD1) {
            Name (_HID, "ELAN0632")
            Name (_CID, "PNP0C50")
            Method (_CRS, 0, Serialized) { Return (RSRC (0x16)) }
            Method (_DSM, 4, Serialized) { Return (0x20) }
        }
        Device (PAD2) {
            Name (_HID, "ELAN061B")
            Method (_CRS, 0, Serialized) { Return (RSRC (0x17)) }
        }
        Device (PAD3) { // a touch screen
            Name (_HID, "ELAN0001")
            Method (_CRS, 0, Serialized) { Return (RSRC (0x18)) }
        }
    }
}
