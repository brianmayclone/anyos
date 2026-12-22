// QEMU-only SSDT: a secondary table that fails while it loads, as on
// notebooks whose graphics table reads firmware memory. The first region is
// a register of the computer and must work. The second lies in memory of the
// system and must stay closed, which ends this table early.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PARTIAL", 1) {
    Scope (\_SB) {
        OperationRegion (FLSH, SystemMemory, 0xFFFFFFF0, 0x10)
        Field (FLSH, ByteAcc, NoLock, Preserve) { RST0, 8 }
        OperationRegion (HGOP, SystemMemory, 0x01000000, 0x10)
        Field (HGOP, ByteAcc, NoLock, Preserve) { HGM0, 8 }
        Name (SEEN, Zero)
        If (LGreater (RST0, Zero)) { Store (One, SEEN) }
        If (LGreater (HGM0, Zero)) { Store (2, SEEN) }
        Name (LATE, One)
    }
}
