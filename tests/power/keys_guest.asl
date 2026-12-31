// SSDT for keys_guest.py. The test writes a number to the scratch register of
// a serial port. The next question for the battery turns it into an event.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "KEYGUEST", 1) {
    Scope (\_SB) {
        OperationRegion (SCRA, SystemIO, 0x2EF, One)
        Field (SCRA, ByteAcc, NoLock, Preserve) { WISH, 8 }
        Name (ARMD, Zero)
        Name (WOKE, Zero)
        Device (VBTN) {
            Name (_HID, "INT33D6")
            Method (VBDL, 0) {}
        }
        Device (WMI0) {
            Name (_HID, "PNP0C14")
            Name (_UID, "TEST")
            Name (_WDG, Buffer () { // ASUS event 0xFF
                0x35, 0xBB, 0x3C, 0x0B, 0xC2, 0xE3, 0xED, 0x45, 0x91, 0xC2, 0x4C, 0x5A, 0x6D, 0x19, 0x5D, 0x1C, 0xFF, 0x00, 0x01, 0x08
            })
            Name (NUM, Zero)
            Method (_WED, 1) { Return (NUM) }
        }
        Device (BAT0) {
            Name (_HID, EisaId ("PNP0C0A"))
            Method (_STA, 0) { Return (0x1F) }
            Method (_BIX, 0) { Return (BINF) }
            Name (BINF, Package (21) {
                One, Zero, 5000, 4000, One, 11200, 300, 100,
                12, 95000, 10, 10, 10, 10, 1, 1, "Test", "000", "LION", "anyOS", Zero
            })
            Method (_BST, 0, Serialized) {
                Store (WISH, Local0)
                Store (Zero, WISH)
                If (LEqual (Local0, One)) { Notify (VBTN, 0xC4) } // louder
                If (LEqual (Local0, 2)) { Store (0x7C, \_SB.WMI0.NUM) Notify (WMI0, 0xFF) } // microphone
                If (LEqual (Local0, 3)) { Notify (VBTN, 0xC0) } // power button
                If (LEqual (Local0, 4)) { Store (One, ARMD) Store (Zero, WOKE) }
                If (LEqual (Local0, 5)) { Store (0x10030, \_SB.WMI0.NUM) Notify (WMI0, 0xFF) } // louder
                // The first question after sleep: the button that woke it
                If (LAnd (ARMD, WOKE)) { Store (Zero, ARMD) Notify (VBTN, 0xC0) }
                Return (Package (4) { 2, 100, 2800, 11000 })
            }
        }
    }
    Method (\_WAK, 1) { Store (One, \_SB.WOKE) Return (Package (2) { Zero, Zero }) }
}
