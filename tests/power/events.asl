// A notebook in the style of a ThinkPad: controller events, lid, adapter,
// special keys and a panel. The keys work only after \_SB._INI has run and
// the host has switched them on.
DefinitionBlock ("", "DSDT", 2, "ANYOS", "EVENTS", 1) {
    Name (DMOD, Zero)
    Name (OSYS, Zero)
    Scope (\_GPE) {
        Method (_E05, 0) { Notify (\_SB.PWRB, 0x80) }
    }
    Scope (\_SB) {
        Method (_INI, 0) { If (_OSI ("Windows 2015")) { Store (2015, OSYS) } }
        // Two processors, the second one starts without a limit of its own
        Processor (CPU0, 0, 0, 0) {
            Name (LESS, 0)
            Method (_PPC, 0) { Return (LESS) }
            Method (_PCT, 0) { Return (\_SB.REGI) }
            Method (_PSS, 0) { Return (\_SB.LIST) }
        }
        Processor (CPU1, 1, 0, 0) {
            Name (LESS, 0)
            Method (_PPC, 0) { Return (LESS) }
            Method (_PCT, 0) { Return (\_SB.REGI) }
            Method (_PSS, 0) { Return (\_SB.LIST) }
        }
        Name (REGI, Package () {
            ResourceTemplate () { Register (FFixedHW, 0, 0, 0) },
            ResourceTemplate () { Register (FFixedHW, 0, 0, 0) }
        })
        Name (LIST, Package () {
            Package () { 2601, 35000, 10, 10, 0x2100, 0x2100 },
            Package () { 2600, 34000, 10, 10, 0x1A00, 0x1A00 },
            Package () { 1800, 20000, 10, 10, 0x1200, 0x1200 },
            Package () { 1200, 12000, 10, 10, 0x0C00, 0x0C00 }
        })
        Device (PWRB) { Name (_HID, EisaId ("PNP0C0C")) }
        Device (LID) {
            Name (_HID, EisaId ("PNP0C0D"))
            Method (_LID, 0) { Return (\_SB.EC0.LIDO) }
        }
        Device (VPC0) {
            Name (_HID, "VPC2004")
            Name (_STA, Zero)
        }
        // Intel's event filter: the functions in FUNS go through _DSM, the
        // others are methods. ON, ARR and LODS show what the host switched on.
        Device (HIDD) {
            Name (_HID, "INTC1070")
            Name (FUNS, Buffer (2) { 0x59, 0x02 })
            Name (MODE, Zero)
            Name (ON, Zero)
            Name (ARR, Zero)
            Name (LODS, Zero)
            Name (CAPS, 0x60000)
            Name (KEY, Zero)
            Method (_DSM, 4, Serialized) {
                If (LNotEqual (Arg0, ToUUID ("eeec56b3-4442-408f-a792-4edd4d758054"))) { Return (Buffer (1) { 0 }) }
                If (LNotEqual (Arg1, One)) { Return (Buffer (1) { 0 }) }
                If (LEqual (Arg2, Zero)) { Return (FUNS) }
                If (LEqual (Arg2, 3)) { Store (DerefOf (Index (Arg3, 0)), ON) Return (Zero) }
                If (LEqual (Arg2, 4)) { Return (KEY) }
                If (LEqual (Arg2, 6)) { Store (DerefOf (Index (Arg3, 0)), ARR) Return (Zero) }
                If (LEqual (Arg2, 9)) { Return (CAPS) }
                Return (Buffer (1) { 0 })
            }
            Method (SETO, 1) { Store (Arg0, ON) }
            Method (SETC, 1) { Store (Arg0, CAPS) }
            Method (SETM, 1) { Store (Arg0, MODE) }
            Method (HDMM, 0) { Return (MODE) }
            Method (HDSM, 1) { Store (Add (Arg0, 0x10), ON) }
            Method (HDEM, 0) { Return (KEY) }
            Method (BTNC, 0) { Return (0x1F) }
            Method (BTNE, 1) { Store (Add (Arg0, 0x100), ARR) }
            Method (HEBC, 0) { Return (Zero) }
            Method (BTNL, 0) { Increment (LODS) }
        }
        Device (VBTN) {
            Name (_HID, "INT33D6")
            Name (LODS, Zero)
            Method (VBDL, 0) { Increment (LODS) }
        }
        Device (GFX0) {
            Name (_HID, "ACPI0099")
            Device (LCD0) {
                Name (_ADR, 0x0400)
                Name (LVL, 50)
                Method (_BCL, 0) { Return (Package () { 80, 50, 10, 25, 50, 75, 100, 50 }) }
                Method (_BCM, 1) { Store (Arg0, LVL) }
                Method (_BQC, 0) { Return (LVL) }
            }
        }
        Device (EC0) {
            Name (_HID, EisaId ("PNP0C09"))
            Name (_GPE, 0x06)
            Name (REGS, Zero)
            Name (_CRS, ResourceTemplate () {
                IO (Decode16, 0x62, 0x62, 1, 1)
                IO (Decode16, 0x66, 0x66, 1, 1)
            })
            Method (_REG, 2) { If (LEqual (Arg0, 3)) { Store (Arg1, REGS) } }
            OperationRegion (ERAM, EmbeddedControl, 0, 0x100)
            Field (ERAM, ByteAcc, NoLock, Preserve) {
                Offset (0x20), ACIN, 8, LIDO, 8, NOTE, 8
            }
            Device (AC) {
                Name (_HID, "ACPI0003")
                Method (_PSR, 0) { Return (ACIN) }
            }
            Method (_Q14, 0) { \_SB.EC0.HKEY.MHKQ (0x1010) }
            Method (_Q15, 0) {
                \_SB.EC0.HKEY.MHKQ (0x1011)
                Notify (\_SB.GFX0.LCD0, 0x87)
            }
            Method (_Q30, 0) { \_SB.CPU0.LESS = 1 Notify (\_SB.CPU0, 0x80) }
            Method (_Q31, 0) { \_SB.CPU1.LESS = 2 Notify (\_SB.CPU1, 0x80) }
            Method (_Q32, 0) {
                \_SB.CPU0.LESS = 0
                \_SB.CPU1.LESS = 4 // behind the end of the list
                Notify (\_SB.CPU0, 0x80)
            }
            Method (_Q26, 0) { Notify (AC, 0x80) }
            // The number of the notification or key is in the controller.
            Method (_Q40, 0) { Notify (\_SB.HIDD, NOTE) }
            Method (_Q41, 0) { \_SB.HIDD.KEY = NOTE Notify (\_SB.HIDD, 0xC0) }
            Method (_Q42, 0) { Notify (\_SB.VBTN, NOTE) }
            Method (_Q2A, 0) { If (REGS) { Notify (LID, 0x80) } }
            Method (_Q6A, 0) { \_SB.EC0.HKEY.MHKQ (0x101B) }
            Device (HKEY) {
                Name (_HID, "LEN0268")
                Name (MASK, Zero)
                Name (LIVE, Zero)
                Name (KEYS, Package (8) { 0, 0, 0, 0, 0, 0, 0, 0 })
                Name (NKEY, Zero)
                Method (MHKV, 0) { Return (0x0200) }
                Method (MHKA, 1) {
                    If (LEqual (Arg0, One)) { Return (0x0800801A) }
                    Return (Zero)
                }
                Method (MHKM, 2, Serialized) {
                    ShiftLeft (One, Subtract (Arg0, One), Local0)
                    If (Arg1) { Or (MASK, Local0, MASK) }
                }
                Method (MHKC, 1) { Store (Arg0, LIVE) }
                Method (MHKQ, 1, Serialized) {
                    If (LAnd (LIVE, LEqual (OSYS, 2015))) {
                        Store (Arg0, Index (KEYS, NKEY))
                        Increment (NKEY)
                        Notify (HKEY, 0x80)
                    }
                }
                Method (MHKP, 0, Serialized) {
                    If (LNot (NKEY)) { Return (Zero) }
                    Decrement (NKEY)
                    Return (DerefOf (Index (KEYS, NKEY)))
                }
            }
        }
    }
}
