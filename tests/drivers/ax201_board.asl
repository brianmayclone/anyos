DefinitionBlock ("", "DSDT", 2, "ANYOS", "QUZTEST", 1) {
    Scope (\_SB) {
        Name (DMOD, One)
        Device (PCI0) {
            Name (_HID, EisaId ("PNP0A08"))
            Name (_BBN, Zero)
            Name (_SEG, Zero)
            Device (CNVW) {
                Name (_ADR, 0x00140003)
                Method (WRDS, 0) {
                    If (DMOD) {
                        Return (Package () { Zero, Package () { 3, 5 },
                            Package () { 7, One, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19 } })
                    }
                    Return (Package () { Zero, Package () { 7, One } })
                }
            }
            Device (EXTR) {
                Name (_ADR, 0x00140004)
                Name (WRDS, Package () { One, Package () { 7, One,
                    1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22 } })
                Name (WGDS, Zero)
            }
        }
    }
}
