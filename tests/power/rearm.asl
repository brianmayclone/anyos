// QEMU only. Let the desktop start, then cross both warning thresholds.
// Recovery to 8% or 19% must not rearm the respective alert. At 9%
// only critical rearms, and at 20% both do. Finish on external power.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PWRREARM", 1) {
    Scope (\_SB) {
        Name (PCNT, Zero)
        Device (AC0) {
            Name (_HID, "ACPI0003")
            Method (_PSR, 0) { If (PCNT >= 18) { Return (One) } Return (Zero) }
        }
        Device (BAT0) {
            Name (_HID, EisaId ("PNP0C0A"))
            Method (_STA, 0) { Return (0x1F) }
            Method (_BIF, 0) {
                Return (Package (13) {
                    Zero, 10000, 10000, One, 11200, 300, 100, 1, 1,
                    "Test", "000", "LION", "anyOS"
                })
            }
            Name (PCTS, Package () { 15, 19, 14, 5, 8, 4, 9, 3, 20, 13, 5 })
            Method (_BST, 0, Serialized) {
                If (PCNT >= 18) { Return (Package (4) { 2, 100, 7000, 11000 }) }
                Increment (PCNT)
                Local0 = Package (4) { One, 100, 6300, 11000 }
                If (PCNT > 7) {
                    Local0[2] = DerefOf (PCTS[PCNT - 8]) * 100
                }
                Return (Local0)
            }
        }
    }
}
