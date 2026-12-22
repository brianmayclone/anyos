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
                Name (WGDS, Package () { One, Package () { 7, 100,101,102,103,104,105,106,107,108,109,110,111,112,113,114,115,116,117 } })
                Name (EWRD, Package () { One, Package () { 7, One, 3 } })
                Name (PPAG, Package () { One, Package () { 7, One } })
                Name (WTAS, Package () { Zero, Package () { 7, One } })
            }
            Device (RP01) {
                Name (_ADR, 0x001C0000)
                Device (PXSX) {
                    Name (_ADR, Zero)
                    Name (WRDS, Package () { Zero, Package () { 7, One,
                        60,61,62,63,64,65,66,67,68,69 } })
                }
            }
            Device (OFFD) {
                Name (_ADR, 0x00140005)
                Name (WRDS, Package () { Zero, Package () { 7, Zero, 10,11,12,13,14,15,16,17,18,19 } })
            }
            Device (NEWR) {
                Name (_ADR, 0x00140006)
                Name (WRDS, Package () { Zero, Package () { 7, One, 10,11,12,13,14,15,16,17,18,19 } })
                Name (WGDS, Package () { 3, Package () { 7, 3, 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27 } })
            }
            Device (BADR) {
                Name (_ADR, 0x00140007)
                Name (WRDS, Package () { Zero, Package () { 7, One, 10,11,12,13,14,15,16,17,18,19 } })
                Name (WGDS, Package () { 3, Package () { 7, 9, 1, 2 } })
            }
        }
    }
}
