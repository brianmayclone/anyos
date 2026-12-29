// QEMU SSDT for changing.rs. The worker samples the adapter before the pack.
// Advance once per sample, including when there is no battery in the slot.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PWRSTEPS", 1) {
    Scope (\_SB) {
        Name (STEP, 4)
        Device (ACA0) {
            Name (_HID, "ACPI0003")
            Method (_PSR, 0, Serialized) {
                STEP = (STEP + One) % 5
                If (STEP >= 3) { Return (One) }
                Return (Zero)
            }
        }
        Device (BATA) {
            Name (_HID, EisaId ("PNP0C0A"))
            Method (_STA, 0) {
                If (STEP == 3) { Return (0x0F) }
                Return (0x1F)
            }
            Method (_BIF, 0) {
                Return (Package (13) {
                    One, 5000, 5000, One, 11200, 300, 100, 1, 1,
                    "Test", "000", "LION", "anyOS"
                })
            }
            Name (LEFT, Zero)
            Method (_BST, 0, Serialized) {
                If (STEP == 4) {
                    LEFT = 2500
                    Return (Package (4) { 2, 500, LEFT, 11200 })
                }
                If (STEP == Zero) { LEFT = 3000 }
                ElseIf (STEP == One) { LEFT = 2000 }
                Else { LEFT = 0xFFFFFFFF }
                Return (Package (4) { One, 500, LEFT, 11200 })
            }
        }
    }
}
