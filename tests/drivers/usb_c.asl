// SPDX-License-Identifier: MIT
// Synthetic direct xHCI at 00:07.0 with HS and SS ports on a shared receptacle.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "TYPECTST", 1) {
    Scope (\_SB) {
        Device (TPCI) {
            Name (_HID, EisaId ("PNP0A08"))
            Name (_UID, 0x7F)
            Name (_BBN, Zero)
            Device (XHC0) {
                Name (_ADR, 0x70000)
                Device (RHUB) {
                    Name (_ADR, Zero)
                    Device (HS01) {
                        Name (_ADR, One)
                        Name (_UPC, Package () {0xFF, 9, 0x19, 0})
                        Name (_PLD, Package () {ToPLD (PLD_Revision=2, PLD_UserVisible=1,
                            PLD_Panel="LEFT", PLD_GroupToken=7, PLD_GroupPosition=2)})
                    }
                    Device (SS01) {
                        Name (_ADR, 5)
                        Method (_UPC, 0) { Return (Package () {1, 9, 0x19, 0}) }
                        Name (_PLD, Package () {ToPLD (PLD_Revision=2, PLD_UserVisible=1,
                            PLD_Panel="LEFT", PLD_GroupToken=7, PLD_GroupPosition=2)})
                    }
                }
            }
        }
    }
}
