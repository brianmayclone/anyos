// Special keys on devices of their own: Panasonic, Toshiba, Fujitsu and
// buttons for the radio. The test sets the next answer, then notifies.
DefinitionBlock ("", "DSDT", 2, "ANYOS", "VENDKEYS", 1) {
    Scope (\_SB) {
        Device (AC) { Name (_HID, "ACPI0003") Name (_PSR, One) }
        Device (PANA) {
            Name (_HID, "MAT0019")
            Name (NEXT, Zero)
            Method (HINF) { Return (NEXT) }
            Method (FIRE, 1) { Store (Arg0, NEXT) Notify (PANA, 0x80) }
            Method (OTHR, 1) { Notify (PANA, Arg0) }
        }
        Device (TOSH) {
            Name (_HID, "TOS6208")
            Name (ENAD, Zero)   // calls of ENAB
            Name (MODE, Zero)   // value of the hotkey register
            Name (QUEO, Zero)   // the queue is switched on
            Name (LEFT, Zero)   // entries in the queue
            Name (KEY0, Zero)
            Name (KEY1, Zero)
            Name (SCIO, Zero)   // opened more often than closed
            Name (ROW, 0x8000)  // answer for the row of keys
            Name (KIND, 0x11)
            Name (DEAD, Zero)   // every answer is a failure
            Name (CALL, Zero)
            Method (ENAB) { Increment (ENAD) }
            Method (GHCI, 6, Serialized) {
                Name (ANSW, Package (6) { 0x8000, 0, 0, 0, 0, 0 })
                Increment (CALL)
                Store (0x8000, Index (ANSW, 0))
                Store (Zero, Index (ANSW, 2))
                If (DEAD) { Store (0x8d20, Index (ANSW, 0)) Return (ANSW) }
                If (LEqual (Arg0, 0xF100)) { Increment (SCIO) Store (0x44, Index (ANSW, 0)) }
                If (LEqual (Arg0, 0xF200)) { Decrement (SCIO) Store (0x44, Index (ANSW, 0)) }
                If (LAnd (LEqual (Arg0, 0xF300), LEqual (Arg1, 0x522))) {
                    If (LEqual (SCIO, One)) { Store (ROW, Index (ANSW, 0)) }
                }
                If (LAnd (LEqual (Arg0, 0xFE00), LAnd (LEqual (Arg1, 0xC000), LEqual (Arg2, 3)))) {
                    Store (Zero, Index (ANSW, 0))
                    Store (KIND, Index (ANSW, 3))
                }
                If (LAnd (LEqual (Arg0, 0xFF00), LEqual (Arg1, 0x1E))) {
                    Store (Arg2, MODE)
                    Store (Zero, Index (ANSW, 0))
                }
                If (LAnd (LEqual (Arg0, 0xFF00), LEqual (Arg1, 0x16))) {
                    Store (Arg2, QUEO)
                    Store (Zero, Index (ANSW, 0))
                }
                If (LAnd (LEqual (Arg0, 0xFE00), LAnd (LEqual (Arg1, 0x16), QUEO))) {
                    If (LEFT) {
                        Decrement (LEFT)
                        Store (Zero, Index (ANSW, 0))
                        Store (KEY0, Index (ANSW, 2))
                        Store (KEY1, KEY0)
                    } Else { Store (0x8C00, Index (ANSW, 0)) }
                }
                Return (ANSW)
            }
            Method (SROW, 2) { Store (Arg0, ROW) Store (Arg1, KIND) }
            Method (SOFF, 1) { Store (Arg0, QUEO) }
            Method (SDED, 1) { Store (Arg0, DEAD) }
            Method (PUSH, 2) {
                Store (Arg0, KEY0)
                Store (Arg1, KEY1)
                Store (One, LEFT)
                If (Arg1) { Store (2, LEFT) }
                Notify (TOSH, 0x80)
            }
        }
        // A newer one that has INFO, tried by the test in place of the first
        Device (TOS2) {
            Name (_HID, "TOS1900")
            Name (NEXT, Zero)
            Method (ENAB) {}
            Method (INFO) { Return (NEXT) }
            Method (SPFC, 6) { Return (Package (6) { 0, 0, 0, 0, 0, 0 }) }
            Method (FIRE, 1) { Store (Arg0, NEXT) Notify (TOS2, 0x80) }
        }
        Device (FUJI) {
            Name (_HID, "FUJ02E3")
            Name (LEFT, 3)      // from before the start
            Name (KEY0, 0x411)
            Name (KEY1, Zero)
            Name (FLAG, Zero)
            Name (ABLE, 0x04000120)
            Name (STUK, Zero)
            Name (CALL, Zero)
            Method (FUNC, 4) {
                Increment (CALL)
                If (LEqual (Arg0, 0x1002)) {
                    If (LNotEqual (Arg1, One)) { Return (0x80000000) }
                    If (STUK) { Return (STUK) }
                    If (LEFT) {
                        Decrement (LEFT)
                        Store (KEY0, Local0)
                        Store (KEY1, KEY0)
                        Return (Local0)
                    }
                    Return (Zero)
                }
                If (LEqual (Arg0, 0x1000)) {
                    If (LEqual (Arg1, Zero)) { Return (ABLE) }
                    If (LEqual (Arg1, One)) { Store (FLAG, Local0) Store (Zero, FLAG) Return (Local0) }
                }
                Return (0x80000000)
            }
            Method (PUSH, 2) {
                Store (Arg0, KEY0)
                Store (Arg1, KEY1)
                Store (One, LEFT)
                If (Arg1) { Store (2, LEFT) }
                Notify (FUJI, 0x80)
            }
            Method (SFLG, 1) { Store (Arg0, FLAG) Notify (FUJI, 0x80) }
            Method (SSTK, 1) { Store (Arg0, STUK) }
            Method (SABL, 1) { Store (Arg0, ABLE) }
        }
        Device (RAD0) { Name (_HID, "HPQ6001") Method (FIRE, 1) { Notify (RAD0, Arg0) } }
        Device (RAD1) { Name (_HID, "ATK4002") Method (FIRE, 1) { Notify (RAD1, Arg0) } }
    }
}
