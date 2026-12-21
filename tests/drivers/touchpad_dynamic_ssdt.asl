DefinitionBlock ("", "SSDT", 2, "ANYOS", "DYNAMICS", 1)
{
    External (\_SB.PCI0.I2C0, DeviceObj)
    External (\_SB.DMOD, IntObj)
    External (\_SB.PWON, FieldUnitObj)
    External (\_SB.TPWR, PowerResObj)
    External (\_SB.PCI0.GPIO, DeviceObj)
    Scope (\_SB.PCI0.I2C0) {
        Device (TPAD) {
            Name (_HID, "TEST0001")
            Method (_CID, 0, NotSerialized) { Return (Package () { "PNP0C50" }) }
            Name (BADR, Zero)
            Name (HREG, Zero)
            Name (CHNG, Zero)
            OperationRegion (GPMM, SystemMemory, 0xFD6E0000, One)
            Field (GPMM, ByteAcc, NoLock, Preserve) { GSEL, 8 }
            Method (_INI, 0, NotSerialized) {
                If (GSEL) {
                    Store (0x2C, BADR)
                    Store (0x1234, HREG)
                } Else {
                    Store (0x2D, BADR)
                    Store (0x4321, HREG)
                }
            }
            Method (_STA, 0, NotSerialized) {
                If (LEqual (\_SB.DMOD, Ones)) { Return (Zero) }
                Return (0x0F)
            }
            Name (RTPL, ResourceTemplate () {
                I2cSerialBusV2 (0x0, ControllerInitiated, 400000,
                    AddressingMode7Bit, "\\_SB.PCI0.I2C0", 0, ResourceConsumer, IDSC, Exclusive)
                GpioInt (Level, ActiveLow, Exclusive, PullDefault, 0,
                    "\\_SB.PCI0.GPIO", 0, ResourceConsumer, , ) { 32 }
            })
            CreateWordField (RTPL, IDSC._ADR, SADD)
            Method (_CRS, 0, Serialized) {
                Store (BADR, SADD)
                Return (RTPL)
            }
            Name (_PR0, Package () { \_SB.TPWR })
            Name (_DEP, Package () { \_SB.PCI0.GPIO })
            Method (_PS0, 0, Serialized) {
                Or (\_SB.PWON, One, \_SB.PWON)
                If (CHNG) {
                    Store (0x2D, BADR)
                }
            }
            Method (_PS3, 0, Serialized) {
                And (\_SB.PWON, 0xFE, \_SB.PWON)
            }
            Method (_DSM, 4, Serialized) {
                // The descriptor is valid only once the shared power resource
                // and the device's D0 transition have both completed.
                If (LNotEqual (\_SB.PWON, 0x81)) { Return (Buffer (One) { 0 }) }
                If (LEqual (Arg0, ToUUID ("3CDFF6F7-4267-4555-AD05-B30A3D8938DE"))) {
                    If (LEqual (Arg2, One)) { Return (HREG) }
                }
                Return (Buffer (One) { 0 })
            }
        }
    }
}
