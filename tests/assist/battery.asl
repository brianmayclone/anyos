// QEMU-only SSDT: a battery at 63% and a power adapter that the test plugs in.
// The spare byte of a serial port that nobody else uses says whether it is:
// `o /b 0x2ef 1` in the monitor. Zero after the start.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "ASSIST", 1) {
    Scope (\_SB) {
        OperationRegion (SPAR, SystemIO, 0x2EF, 1)
        Field (SPAR, ByteAcc, NoLock, Preserve) { DATA, 8 }
        Method (PLUG, 0) { Return (LEqual (DATA, One)) }
        Device (AC0) {
            Name (_HID, "ACPI0003")
            Method (_PSR, 0) { If (PLUG ()) { Return (One) } Return (Zero) }
        }
        Device (BAT0) {
            Name (_HID, EisaId ("PNP0C0A"))
            Method (_STA, 0) { Return (0x1f) }
            Name (BINF, Package (21) {
                One, Zero, 5000, 4000, One, 11200, 300, 100,
                12, 95000, 10, 10, 10, 10, 1, 1, "Test", "000", "LION", "anyOS", Zero
            })
            Method (_BIX, 0) { Return (BINF) }
            Method (_BST, 0) {
                If (PLUG ()) { Return (Package (4) { 2, 900, 2520, 11000 }) }
                Return (Package (4) { One, 900, 2520, 11000 })
            }
        }
    }
}
