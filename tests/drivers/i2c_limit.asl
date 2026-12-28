// Nine distinct targets and a duplicate at the same address.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PADLIMIT", 1)
{
    External (\_SB.PCI0.I2C0, DeviceObj)
    Scope (\_SB.PCI0.I2C0) {
        Method (RSRC, 1, Serialized) {
            Name (BUF0, ResourceTemplate () {
                I2cSerialBusV2 (0x30, ControllerInitiated, 400000, AddressingMode7Bit,
                    "\\_SB.PCI0.I2C0", 0, ResourceConsumer, BUS0, Exclusive)
                Interrupt (ResourceConsumer, Level, ActiveLow, Exclusive) { 0x21 }
            })
            CreateWordField (BUF0, BUS0._ADR, ADDR)
            Store (Arg0, ADDR)
            Return (BUF0)
        }
        Device (PAD0) {
            Name (_HID, "PNP0C50")
            Method (_CRS, 0, Serialized) { Return (RSRC (0x30)) }
            Method (_DSM, 4, Serialized) { Return (One) }
        }
        Device (PAD1) {
            Name (_HID, "PNP0C50")
            Method (_CRS, 0, Serialized) { Return (RSRC (0x30)) }
            Method (_DSM, 4, Serialized) { Return (One) }
        }
        Device (PAD2) {
            Name (_HID, "PNP0C50")
            Method (_CRS, 0, Serialized) { Return (RSRC (0x31)) }
            Method (_DSM, 4, Serialized) { Return (One) }
        }
        Device (PAD3) {
            Name (_HID, "PNP0C50")
            Method (_CRS, 0, Serialized) { Return (RSRC (0x32)) }
            Method (_DSM, 4, Serialized) { Return (One) }
        }
        Device (PAD4) {
            Name (_HID, "PNP0C50")
            Method (_CRS, 0, Serialized) { Return (RSRC (0x33)) }
            Method (_DSM, 4, Serialized) { Return (One) }
        }
        Device (PAD5) {
            Name (_HID, "PNP0C50")
            Method (_CRS, 0, Serialized) { Return (RSRC (0x34)) }
            Method (_DSM, 4, Serialized) { Return (One) }
        }
        Device (PAD6) {
            Name (_HID, "PNP0C50")
            Method (_CRS, 0, Serialized) { Return (RSRC (0x35)) }
            Method (_DSM, 4, Serialized) { Return (One) }
        }
        Device (PAD7) {
            Name (_HID, "PNP0C50")
            Method (_CRS, 0, Serialized) { Return (RSRC (0x36)) }
            Method (_DSM, 4, Serialized) { Return (One) }
        }
        Device (PAD8) {
            Name (_HID, "PNP0C50")
            Method (_CRS, 0, Serialized) { Return (RSRC (0x37)) }
            Method (_DSM, 4, Serialized) { Return (One) }
        }
        Device (PAD9) {
            Name (_HID, "PNP0C50")
            Method (_CRS, 0, Serialized) { Return (RSRC (0x38)) }
            Method (_DSM, 4, Serialized) { Return (One) }
        }
    }
}
