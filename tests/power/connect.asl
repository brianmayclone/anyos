// QEMU-only SSDT: `_REG` of the embedded controller needs a register that no
// table touches while it loads. It runs once, so the register has to be within
// reach by then. The lid tells whether it was: open if so, otherwise closed.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "CONNECT", 1) {
    Scope (\_SB) {
        Name (SEEN, Zero)
        // Identification of the HPET, read only
        OperationRegion (HPTR, SystemMemory, 0xFED00000, 0x08)
        Field (HPTR, DWordAcc, NoLock, Preserve) { , 16, HVID, 16 }
        Device (EC0) {
            Name (_HID, EisaId ("PNP0C09"))
            Name (_GPE, 0x10)
            Name (_CRS, ResourceTemplate () {
                IO (Decode16, 0x62, 0x62, 0, 1)
                IO (Decode16, 0x66, 0x66, 0, 1)
            })
            OperationRegion (ERAM, EmbeddedControl, 0, 0xFF)
            Field (ERAM, ByteAcc, NoLock, Preserve) { ECR0, 8 }
            Method (_REG, 2) {
                If (LAnd (LEqual (Arg0, 3), LEqual (Arg1, One))) {
                    If (LEqual (HVID, 0x8086)) { Store (One, SEEN) }
                }
            }
        }
        Device (LID0) {
            Name (_HID, EisaId ("PNP0C0D"))
            Method (_LID) { Return (SEEN) }
        }
    }
}
