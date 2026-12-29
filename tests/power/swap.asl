// QEMU only. Swap slots with no empty sample. Each pack holds a constant charge.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PWRSWAP", 1) {
    Scope (\_SB) {
        Name (STEP, Zero)
        Device (ACA0) {
            Name (_HID, "ACPI0003")
            Method (_PSR, 0, Serialized) {
                STEP++
                Return (Zero)
            }
        }
        Name (BINF, Package (13) {
            Zero, 50000, 45000, One, 11200, 300, 100, 1, 1,
            "Test", "000", "LION", "anyOS"
        })
        Device (BATA) {
            Name (_HID, EisaId ("PNP0C0A"))
            Method (_STA, 0) {
                If (STEP > 24) { Return (0x0F) }
                Return (0x1F)
            }
            Method (_BIF, 0) { Return (BINF) }
            Method (_BST, 0) {
                Return (Package (4) { One, 0xFFFFFFFF, 40000, 11000 })
            }
        }
        Device (BATB) {
            Name (_HID, EisaId ("PNP0C0A"))
            Method (_STA, 0) {
                If (STEP <= 24) { Return (0x0F) }
                Return (0x1F)
            }
            Method (_BIF, 0) { Return (BINF) }
            Method (_BST, 0) {
                Return (Package (4) { One, 0xFFFFFFFF, 30000, 11000 })
            }
        }
    }
}
