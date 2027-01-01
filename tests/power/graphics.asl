// A notebook whose second graphics card sits behind a bridge. Its slot is described
// twice, as on real notebooks, and only the second one has the methods.
DefinitionBlock ("", "DSDT", 2, "ANYOS", "GRAPHICS", 2) {
    Scope (\_SB) {
        Device (AC) { Name (_HID, "ACPI0003") Name (_PSR, One) }
        Method (AWAY) { Return (One) }
        Device (PCI0) {
            Name (_HID, EisaId ("PNP0A08"))
            Name (_CID, EisaId ("PNP0A03"))
            Name (_BBN, Zero)
            Device (GFX0) {
                Name (_ADR, 0x00020000)
                Method (WHO) { Return ("first") }
                Device (LCD0) {
                    Name (_ADR, 0x80010400)
                    Method (_DCS) { Return (0x1F) }
                }
            }
            Device (RP05) {
                Name (_ADR, 0x001C0004)
                Device (PXSX) { Name (_ADR, Zero) }
                Device (PEGP) {
                    Name (_ADR, Zero)
                    Name (BIOS, Buffer (0x1800) { 0x55, 0xAA, 0x0C })
                    Method (_ROM, 2) { Return (Mid (BIOS, Arg0, Arg1)) }
                    Method (WHO) { Return ("second") }
                    Method (NONE) { }
                    Method (WIDE) { Return (0x1122334455667788) }
                    // What came in, one after the other
                    Method (_DSM, 4) {
                        Local0 = Package (5) { }
                        Local1 = Package (2) { }
                        Local1 [Zero] = DerefOf (Arg3 [One])
                        Local1 [One] = 7
                        Local0 [0] = Arg0
                        Local0 [1] = Arg1
                        Local0 [2] = Arg2
                        Local0 [3] = DerefOf (Arg3 [Zero])
                        Local0 [4] = Local1
                        Return (Local0)
                    }
                    Name (FEW, Package () { One })
                    Method (BAD) { Return (DerefOf (FEW [5])) }
                }
            }
        }
    }
}
