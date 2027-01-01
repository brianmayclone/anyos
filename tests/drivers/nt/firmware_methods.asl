// The test card in slot 8, as a notebook describes its second graphics card: the
// BIOS of the card comes from a method, and there is no other way to it.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "CARDROM", 1) {
    External (\_SB.PCI0, DeviceObj)
    Scope (\_SB.PCI0) {
        Device (GPU8) {
            Name (_ADR, 0x00080000)
            Name (BIOS, Buffer (0x40) { 0x55, 0xAA, 0x0C, 0x42 })
            Method (_ROM, 2) { Return (Mid (BIOS, Arg0, Arg1)) }
        }
    }
}
