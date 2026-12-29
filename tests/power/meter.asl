// QEMU only. Two packs lose different amounts per sample. Neither reports
// instantaneous power. The average must use both losses and elapsed time.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PWRMETER", 1) {
    Scope (\_SB) {
        Device (ACA0) {
            Name (_HID, "ACPI0003")
            Method (_PSR, 0) { Return (Zero) }
        }
        Name (BINF, Package (13) {
            Zero, 50000, 45000, One, 11200, 300, 100, 1, 1,
            "Test", "000", "LION", "anyOS"
        })
        Device (BATA) {
            Name (_HID, EisaId ("PNP0C0A"))
            Method (_STA, 0) { Return (0x1F) }
            Method (_BIF, 0) { Return (BINF) }
            Name (LEFT, 40010)
            Method (_BST, 0, Serialized) {
                If (LEFT >= 10) { LEFT -= 10 }
                Return (Package (4) { One, 0xFFFFFFFF, LEFT, 11000 })
            }
        }
        Device (BATB) {
            Name (_HID, EisaId ("PNP0C0A"))
            Method (_STA, 0) { Return (0x1F) }
            Method (_BIF, 0) { Return (BINF) }
            Name (LEFT, 30015)
            Method (_BST, 0, Serialized) {
                If (LEFT >= 15) { LEFT -= 15 }
                Return (Package (4) { One, 0xFFFFFFFF, LEFT, 11000 })
            }
        }
    }
}
