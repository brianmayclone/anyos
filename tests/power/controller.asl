// QEMU-only SSDT: an embedded controller without hardware behind it. Its
// presence makes anyOS set the keyboard up again once ACPI is running.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "CONTROL", 1) {
    Scope (\_SB) {
        Device (EC0) {
            Name (_HID, EisaId ("PNP0C09"))
            Name (_GPE, 0x10)
            Name (_CRS, ResourceTemplate () {
                IO (Decode16, 0x62, 0x62, 0, 1)
                IO (Decode16, 0x66, 0x66, 0, 1)
            })
        }
    }
}
