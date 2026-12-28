// QEMU-only SSDT: half a battery and no power adapter, so that anyOS goes to
// sleep by itself. Give it to QEMU together with panel.asl.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "BATTERY", 1) {
    Scope (\_SB) {
        Device (ACA0) {
            Name (_HID, "ACPI0003")
            Method (_PSR, 0) { Return (Zero) }
        }
        Device (BATA) {
            Name (_HID, EisaId ("PNP0C0A"))
            Method (_STA, 0) { Return (0x1F) }
            Method (_BIF, 0) {
                Return (Package (13) { One, 5000, 5000, One, 11200, 300, 100, 1, 1, "Test", "000", "LION", "anyOS" })
            }
            Name (LEFT, 2500)
            Method (_BST, 0) { Return (Package (4) { One, 500, LEFT, 11200 }) }
        }
    }
}
