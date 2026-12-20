// The bus and GPIO controller are declared in the DSDT; the touchpad and
// its resource methods live in a later SSDT.
DefinitionBlock ("", "DSDT", 2, "ANYOS", "DYNAMICP", 1)
{
    Scope (\_SB) {
        Name (DMOD, One)
        OperationRegion (PWMM, SystemMemory, 0x90000000, One)
        Field (PWMM, ByteAcc, NoLock, Preserve) { PWON, 8 }
        PowerResource (TPWR, 0, 0) {
            Method (_STA, 0, NotSerialized) {
                Return (LNotEqual (And (PWON, 0x80), Zero))
            }
            Method (_ON, 0, Serialized) { Or (PWON, 0x80, PWON) }
            Method (_OFF, 0, Serialized) { And (PWON, 0x7F, PWON) }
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
                Name (_HID, "INTC1055")
                Name (_STA, 0x0F)
                Name (_CRS, ResourceTemplate () {
                    Memory32Fixed (ReadWrite, 0xFD6E0000, 0x10000)
                    Memory32Fixed (ReadWrite, 0xFD6D0000, 0x10000)
                    Memory32Fixed (ReadWrite, 0xFD6B0000, 0x10000)
                    Memory32Fixed (ReadWrite, 0xFD6A0000, 0x10000)
                    Interrupt (ResourceConsumer, Level, ActiveLow, Shared) { 0x1E }
                })
            }
        }
    }
}
