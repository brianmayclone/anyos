// QEMU only. A single absent sample between two packs in the same slot.
// The 30 Wh reading requires both the empty _STA and a fresh _BIF.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PWREMPTY", 1) {
    Scope (\_SB) {
        Device (ACA0) {
            Name (_HID, "ACPI0003")
            Method (_PSR, 0) { Return (Zero) }
        }
        Device (BATA) {
            Name (_HID, EisaId ("PNP0C0A"))
            Name (NSMP, Zero)
            Name (GONE, Zero)
            Name (RPLC, Zero)
            Method (_STA, 0, Serialized) {
                If ((NSMP == 23) && !GONE) {
                    GONE = One
                    Return (0x0F)
                }
                Return (0x1F)
            }
            Method (_BIF, 0, Serialized) {
                If (GONE) { RPLC = One }
                Return (Package (13) {
                    Zero, 50000, 45000, One, 11200, 300, 100, 1, 1,
                    "Test", "000", "LION", "anyOS"
                })
            }
            Method (_BST, 0, Serialized) {
                Increment (NSMP)
                If (RPLC) { Return (Package (4) { One, 0xFFFFFFFF, 30000, 11000 }) }
                Return (Package (4) { One, 0xFFFFFFFF, 40000, 11000 })
            }
        }
    }
}
