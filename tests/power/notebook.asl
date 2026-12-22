// QEMU-only SSDT: a notebook with battery, lid and panel. The battery is read
// every five seconds, which presses a brightness key at the fourth reading and
// closes the lid at the readings that LIDN names.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "NOTEBOOK", 1) {
    Scope (\_SB) {
        Name (PCNT, Zero)
        Name (LIDN, 9)
        Device (AC0) {
            Name (_HID, "ACPI0003")
            Method (_PSR, 0) { Return (Zero) }
        }
        Device (LID0) {
            Name (_HID, EisaId ("PNP0C0D"))
            Name (OPEN, One)
            Method (_LID, 0) { Return (OPEN) }
        }
        Device (GFX9) {
            Name (_HID, "ACPI0099")
            Device (LCD0) {
                Name (_ADR, 0x0400)
                Name (LVL, 50)
                Method (_BCL, 0) { Return (Package () { 80, 50, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100 }) }
                Method (_BCM, 1) { Store (Arg0, LVL) }
                Method (_BQC, 0) { Return (LVL) }
            }
        }
        Device (BAT0) {
            Name (_HID, EisaId ("PNP0C0A"))
            Method (_STA, 0) { Return (0x1f) }
            Name (BINF, Package (21) {
                One, Zero, 5000, 4000, One, 11200, 300, 100,
                12, 95000, 10, 10, 10, 10, 1, 1, "Test", "000", "LION", "anyOS", Zero
            })
            Method (_BIX, 0) { Return (BINF) }
            Method (_BST, 0, Serialized) {
                Increment (PCNT)
                If (LEqual (PCNT, 4)) { Notify (\_SB.GFX9.LCD0, 0x86) }
                If (LEqual (PCNT, LIDN)) {
                    Store (Zero, \_SB.LID0.OPEN)
                    Notify (\_SB.LID0, 0x80)
                }
                If (LEqual (PCNT, Add (LIDN, 1))) {
                    Store (One, \_SB.LID0.OPEN)
                    Notify (\_SB.LID0, 0x80)
                }
                Return (Package (4) { One, 900, 2520, 11000 })
            }
        }
    }
}
