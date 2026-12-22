// Touchpad of tests/drivers/i2c_pad.py behind an AMD controller, which exists
// only in ACPI. QEMU has to run on an AMD processor with -cpu host. Move BAR 0
// of the emulated device to 0xFEDC3000 while the kernel starts:
//     o /4 0xcf8 0x8000a810
//     o /4 0xcfc 0xfedc3000
// The interrupt is described in touchpad_ssdt.asl.
DefinitionBlock ("", "SSDT", 2, "ANYOS", "PADAMD", 1)
{
    Scope (\_SB) {
        Device (I2CA) {
            Name (_HID, "AMDI0010")
            Name (_CRS, ResourceTemplate () {
                Memory32Fixed (ReadWrite, 0xFEDC3000, 0x1000)
                Interrupt (ResourceConsumer, Level, ActiveHigh, Shared) { 0x16 }
            })
            Device (TPAD) {
                Name (_HID, "TEST0001")
                Name (_CID, EisaId ("PNP0C50"))
                Name (_STA, 0x0F)
                Name (_CRS, ResourceTemplate () {
                    I2cSerialBusV2 (0x002C, ControllerInitiated, 400000,
                        AddressingMode7Bit, "\\_SB.I2CA", 0, ResourceConsumer, , Exclusive)
                    Interrupt (ResourceConsumer, Level, ActiveLow, Exclusive) { 0x15 }
                })
                Method (_DSM, 4, Serialized) {
                    If (LEqual (Arg0, ToUUID ("3CDFF6F7-4267-4555-AD05-B30A3D8938DE"))) {
                        If (LEqual (Arg2, One)) { Return (0x20) }
                    }
                    Return (Buffer (One) { 0 })
                }
            }
        }
    }
}
