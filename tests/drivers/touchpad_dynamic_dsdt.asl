// The bus and GPIO controller are declared in the DSDT; the touchpad and
// its resource methods live in a later SSDT.
DefinitionBlock ("", "DSDT", 2, "ANYOS", "DYNAMICP", 1)
{
    // This firmware range is intentionally absent from the host map.
    OperationRegion (BADM, SystemMemory, 0xDEAD0000, One)
    Field (BADM, ByteAcc, NoLock, Preserve) { BERR, 8 }
    Scope (\_SB) {
        Name (DMOD, One)
        Name (CMOD, Zero)
        Method (_OSC, 4, Serialized) {
            CreateDWordField (Arg3, 0, STAT)
            CreateDWordField (Arg3, 4, SUPP)
            If (LOr (LNotEqual (STAT, One), LNotEqual (Arg1, One))) {
                Store (2, STAT)
                Return (Arg3)
            }
            If (LEqual (Arg0, ToUUID ("0811B06E-4A27-44F9-8D60-3CBBC22E7B48"))) {
                If (LOr (LNotEqual (Arg2, 2), LNotEqual (SUPP, 0x40000))) {
                    Store (2, STAT)
                }
                If (LEqual (DMOD, Ones)) { Store (Zero, SUPP) }
                Return (Arg3)
            }
            If (LEqual (Arg0, ToUUID ("23A0D13A-26AB-486C-9C5F-0FFA525A575A"))) {
                CreateDWordField (Arg3, 8, CTRL)
                If (LOr (LNotEqual (Arg2, 3), LNotEqual (SUPP, Zero))) {
                    Store (2, STAT)
                }
                If (LNotEqual (CTRL, 2)) { Store (2, STAT) }
                If (LEqual (DMOD, Zero)) { Store (Zero, CTRL) }
                Return (Arg3)
            }
            Store (4, STAT)
            Return (Arg3)
        }
        OperationRegion (PWMM, SystemMemory, 0x90000000, One)
        Field (PWMM, ByteAcc, NoLock, Preserve) { PWON, 8 }
        PowerResource (TPWR, 0, 0) {
            Method (_STA, 0, NotSerialized) {
                Return (LNotEqual (And (PWON, 0x80), Zero))
            }
            Method (_ON, 0, Serialized) { Or (PWON, 0x80, PWON) }
            Method (_OFF, 0, Serialized) { And (PWON, 0x7F, PWON) }
        }
        Name (KDIS, Zero)
        Device (KPAR) {
            Name (_HID, "TEST0002")
            Method (_STA, 0, NotSerialized) {
                If (\_SB.KDIS) { Return (Zero) }
                Return (0x0F)
            }
            Device (KBD0) {
                Name (_HID, "MSFT0001")
                Name (_CID, Package () { EisaId ("PNP0303") })
                Method (_STA, 0, NotSerialized) {
                    If (LEqual (DMOD, Ones)) { Return (Zero) }
                    Return (0x0F)
                }
                Name (KRES, ResourceTemplate () {
                    IO (Decode16, 0x60, 0x60, 1, 1)
                    IO (Decode16, 0x64, 0x64, 1, 1)
                    IRQ (Edge, ActiveHigh, Exclusive) { 1 }
                })
                Name (BRES, ResourceTemplate () {
                    IO (Decode16, 0x60, 0x60, 1, 1)
                    IO (Decode16, 0x64, 0x64, 1, 1)
                    IRQ (Edge, ActiveHigh, Exclusive) { 3 }
                })
                Method (_CRS, 0, NotSerialized) {
                    If (DMOD) { Return (KRES) }
                    Return (BRES)
                }
            }
        }
        Device (OTHR) {
            Name (_HID, "TEST9999")
            Method (_INI, 0, Serialized) { Or (PWON, 0x10, PWON) }
        }
        Device (PCI0) {
            Name (_HID, EisaId ("PNP0A08"))
            Name (_BBN, Zero)
            Name (_SEG, Zero)
            Device (I2C0) {
                Method (_ADR, 0, NotSerialized) { Return (0x00150000) }
                Name (_STA, 0x0F)
            }
            Device (GPIO) {
                Method (_HID, 0, NotSerialized) {
                    If (CMOD) { Return ("INT34BB") }
                    Return ("INTC1055")
                }
                Name (_STA, 0x0F)
                Name (CRES, ResourceTemplate () {
                    Memory32Fixed (ReadWrite, 0xFD6E0000, 0x10000)
                    Memory32Fixed (ReadWrite, 0xFD6D0000, 0x10000)
                    Memory32Fixed (ReadWrite, 0xFD6B0000, 0x10000)
                    Interrupt (ResourceConsumer, Level, ActiveLow, Shared) { 0x1E }
                })
                Name (TRES, ResourceTemplate () {
                    Memory32Fixed (ReadWrite, 0xFD6E0000, 0x10000)
                    Memory32Fixed (ReadWrite, 0xFD6D0000, 0x10000)
                    Memory32Fixed (ReadWrite, 0xFD6B0000, 0x10000)
                    Memory32Fixed (ReadWrite, 0xFD6A0000, 0x10000)
                    Interrupt (ResourceConsumer, Level, ActiveLow, Shared) { 0x1E }
                })
                Method (_CRS, 0, NotSerialized) {
                    If (LEqual (CMOD, One)) { Return (CRES) }
                    Return (TRES)
                }
            }
        }
    }
}
