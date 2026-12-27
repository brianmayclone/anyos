// QEMU-only SSDT: a computer with a panel and nothing else of a notebook. Every
// change of the brightness goes to the debug console at port 0x402, so a test
// sees when the display goes dark: "-device isa-debugcon,iobase=0x402,chardev=…".
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PANEL", 1) {
    Scope (\_SB) {
        Device (GFX9) {
            Name (_HID, "ACPI0099")
            OperationRegion (DBGC, SystemIO, 0x0402, One)
            Field (DBGC, ByteAcc, NoLock, Preserve) { CONS, 8 }
            Device (LCD0) {
                Name (_ADR, 0x0400)
                Name (LVL, 50)
                Method (_BCL, 0) { Return (Package () { 80, 50, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100 }) }
                Method (_BCM, 1) {
                    Store (Arg0, LVL)
                    If (LLessEqual (Arg0, 10)) { Store (0x64, CONS) } Else { Store (0x4C, CONS) } // d or L, the darkest is 10
                    Store (0x0A, CONS)
                }
                Method (_BQC, 0) { Return (LVL) }
            }
        }
    }
}
