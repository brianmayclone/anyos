// QEMU only. Same slot and energy at 10 V, expressed first in mWh,
// then in mAh. Switch on the next _BIF read so cached units stay valid.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PWRUNITS", 1) {
    Scope (\_SB) {
        Device (ACA0) {
            Name (_HID, "ACPI0003")
            Method (_PSR, 0) { Return (Zero) }
        }
        Device (BATA) {
            Name (_HID, EisaId ("PNP0C0A"))
            Method (_STA, 0) { Return (0x1F) }
            Name (INFO, Zero)
            Method (_BIF, 0, Serialized) {
                Increment (INFO)
                If (INFO == One) {
                    Return (Package (13) {
                        Zero, 50000, 45000, One, 10000, 3000, 1000, 10, 10,
                        "Test", "000", "LION", "anyOS"
                    })
                }
                Return (Package (13) {
                    One, 5000, 4500, One, 10000, 300, 100, 1, 1,
                    "Test", "000", "LION", "anyOS"
                })
            }
            Method (_BST, 0) {
                If (INFO == One) {
                    Return (Package (4) { One, 0xFFFFFFFF, 40000, 10000 })
                }
                Return (Package (4) { One, 0xFFFFFFFF, 4000, 10000 })
            }
        }
    }
}
