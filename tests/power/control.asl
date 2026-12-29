DefinitionBlock ("", "DSDT", 2, "ANYOS", "PWRTEST", 1) {
    Name (DMOD, Zero)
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
