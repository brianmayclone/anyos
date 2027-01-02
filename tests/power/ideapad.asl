// The keys of an IdeaPad. Two registers hold them, and an answer takes a while.
DefinitionBlock ("", "DSDT", 2, "ANYOS", "IDEAPAD", 1) {
    Scope (\_SB) {
        Device (AC) { Name (_HID, "ACPI0003") Name (_PSR, One) }
        Device (VPC0) {
            Name (_HID, "VPC2004")
            Name (LOWR, Zero)
            Name (UPPR, Zero)
            Name (BUSY, Zero)
            Name (ANSW, Zero)
            Method (VPCW, 2, Serialized) {
                If (LEqual (Arg0, Zero)) { Store (Arg1, ANSW) Return (Zero) }
                // Right after the command the answer is not there yet.
                Store (3, BUSY)
                If (LEqual (Arg1, 0x10)) { Store (LOWR, ANSW) Store (Zero, LOWR) }
                If (LEqual (Arg1, 0x1A)) { Store (UPPR, ANSW) Store (Zero, UPPR) }
                Return (Zero)
            }
            Method (VPCR, 1, Serialized) {
                If (LEqual (Arg0, One)) {
                    If (BUSY) { Decrement (BUSY) Return (One) }
                    Return (Zero)
                }
                If (BUSY) { Return (0xEE) }
                Return (ANSW)
            }
            Method (KEY, 1) { Store (And (Arg0, 0xFF), LOWR) Store (ShiftRight (Arg0, 8), UPPR) Notify (VPC0, 0x80) }
        }
    }
}
