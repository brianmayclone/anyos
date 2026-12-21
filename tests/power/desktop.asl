// QEMU-only SSDT. Each _BST poll advances through discharge, two
// threshold crossings and a return to external power.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PWRDESK", 1) {
    Scope (\_SB) {
        Name (PCNT, Zero)
        Device (AC0) {
            Name (_HID, "ACPI0003")
            Method (_PSR, 0) { If (PCNT >= 8) { Return (One) } Return (Zero) }
        }
        Device (BAT0) {
            Name (_HID, EisaId ("PNP0C0A"))
            Method (_STA, 0) { Return (0x1f) }
            Method (_BIX, 0) { Return (BINF) }
            Name (BINF, Package (21) {
                One, Zero, 5000, 4000, One, 11200, 300, 100,
                12, 95000, 10, 10, 10, 10, 1, 1, "Test", "000", "LION", "anyOS", Zero
            })
            Method (_BST, 0, Serialized) {
                Increment (PCNT)
                If (PCNT <= 4) { Return (Package (4) { One, 100, 2520, 11000 }) }
                If (PCNT <= 6) { Return (Package (4) { One, 100, 560, 11000 }) }
                If (PCNT <= 8) { Return (Package (4) { 5, 100, 160, 11000 }) }
                Return (Package (4) { 2, 100, 2800, 11000 })
            }
        }
    }
}
