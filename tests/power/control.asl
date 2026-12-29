DefinitionBlock ("", "DSDT", 2, "ANYOS", "PWRTEST", 1) {
    Name (DMOD, Zero)
    Scope (\_SB) {
        Processor (CPU0, 0, 0, 0) {
            Name (_PCT, Package () {
                ResourceTemplate () { Register (FFixedHW, 0, 0, 0) },
                ResourceTemplate () { Register (FFixedHW, 0, 0, 0) }
            })
            Name (_PSS, Package () {
                Package () { 2667, 35000, 10, 10, 21, 21 },
                Package () { 2666, 34000, 10, 10, 20, 20 },
                Package () { 1200, 12000, 10, 10, 9, 9 }
            })
        }
        Processor (CPU1, 1, 0, 0) {
            Name (MODE, 0)
            Method (GOOD, 0) { MODE = 0 }
            Method (NEXT, 0) { MODE = 1 }
            Method (LESS, 0) { MODE = 2 }
            Method (PORT, 0) { MODE = 3 }
            Method (FAIL, 0) { MODE = 4 }
            Method (_PPC, 0) {
                If (MODE == 4) { Return (\_SB.NONE) }
                Return (MODE == 2 || MODE == 3)
            }
            Name (OWN, Package () {
                ResourceTemplate () { Register (FFixedHW, 0, 0, 0) },
                ResourceTemplate () { Register (FFixedHW, 0, 0, 0) }
            })
            Name (OTHR, Package () {
                ResourceTemplate () { Register (FFixedHW, 0, 0, 0) },
                ResourceTemplate () { Register (SystemIO, 8, 0, 0xB2) }
            })
            Method (_PCT, 0) {
                If (MODE == 3) { Return (OTHR) }
                Return (OWN)
            }
            Method (_PSS, 0, Serialized) {
                If (MODE == 2) { Return (Package () { Package () { 2666, 0, 0, 0, 0x10000, 0 } }) }
                Local0 = Package () {
                    Package () { 2667, 35000, 10, 10, 21, 21 },
                    Package () { 2666, 34000, 10, 10, 20, 20 },
                    Package () { 1200, 12000, 10, 10, 9, 9 }
                }
                If (MODE == 1) { DerefOf (Local0[2])[4] = 10 }
                Return (Local0)
            }
        }
        Device (CPU2) {
            Name (_HID, "ACPI0007")
            Name (HERE, 0)
            Method (SHOW, 0) { HERE = 0x0f }
            Method (HIDE, 0) { HERE = 0 }
            Method (_STA, 0) { Return (HERE) }
        }
    }
    Scope (\_TZ) {
        // Through the controller, broken, without a sensor
        ThermalZone (TZ00) { Method (_TMP, 0) { Return (\_SB.EC0.HEAT * 10 + 2732) } }
        ThermalZone (TZ01) { Method (_TMP, 0) { Return (\_SB.NONE) } }
        ThermalZone (TZ02) { Method (_TMP, 0) { Return (2732) } }
    }
    External (\_SB.NONE)
    Scope (\_SB) {
        Device (EC0) {
            Name (_HID, EisaId ("PNP0C09"))
            Name (_CRS, ResourceTemplate () {
                IO (Decode16, 0x62, 0x62, 1, 1)
                IO (Decode16, 0x66, 0x66, 1, 1)
            })
            OperationRegion (ERAM, EmbeddedControl, 0, 0x100)
            Field (ERAM, ByteAcc, NoLock, Preserve) {
                Offset (0x10), PAGE, 8, Offset (0x12), PDAT, 16,
                Offset (0x20), ACIN, 8, PACK, 8, HEAT, 8
            }
            Device (AC) {
                Name (_HID, "ACPI0003")
                Method (_PSR, 0) { Return (ACIN) }
            }
            Device (BAT0) {
                Name (_HID, EisaId ("PNP0C0A"))
                Method (_STA, 0) {
                    If (PACK) { Return (0x1f) }
                    Return (0x0f)
                }
                Method (_BIF, 0, Serialized) {
                    Local0 = Package (13) {
                        Zero, 5000, Zero, One, 11200, 300, 100, 1, 1,
                        "Test", "000", "LION", "anyOS"
                    }
                    Local0[2] = GPAG (1)
                    Return (Local0)
                }
                // Capacity and charge share two bytes behind a page select.
                Method (GPAG, 1, Serialized) {
                    PAGE = Arg0
                    Sleep (1)
                    Return (PDAT)
                }
                Name (LEFT, Zero)
                Method (_BST, 0, Serialized) {
                    LEFT = GPAG (2)
                    Local0 = Package (4) { One, 200, LEFT, 11000 }
                    If (ACIN) { Local0[0] = 2 }
                    Return (Local0)
                }
            }
        }
    }
}
