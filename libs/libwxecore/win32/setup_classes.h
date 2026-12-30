// The device setup classes of Windows by name. A game asks for one of them
// before it lists the devices of that class.
#define CLASS(name, a, b, c, ...) {name, {a, b, c, {__VA_ARGS__}}}
#define CLASS_CE(name, id) CLASS(name, 0x4d36e900 | id, 0xe325, 0x11ce, 0xbf, 0xc1, 8, 0, 0x2b, 0xe1, 3, 0x18)
static const struct { const char *name; struct { u32 a; u16 b, c; uint8_t d[8]; } id; } setup_classes[] = {
    CLASS_CE("CDROM", 0x65), CLASS_CE("DiskDrive", 0x67), CLASS_CE("Display", 0x68), CLASS_CE("FDC", 0x69),
    CLASS_CE("HDC", 0x6a), CLASS_CE("Keyboard", 0x6b), CLASS_CE("MEDIA", 0x6c), CLASS_CE("Modem", 0x6d),
    CLASS_CE("Monitor", 0x6e), CLASS_CE("Mouse", 0x6f), CLASS_CE("Net", 0x72), CLASS_CE("Ports", 0x78),
    CLASS_CE("Printer", 0x79), CLASS_CE("SCSIAdapter", 0x7b), CLASS_CE("System", 0x7d), CLASS_CE("FloppyDisk", 0x80),
    CLASS("HIDClass", 0x745a17a0, 0x74d3, 0x11d0, 0xb6, 0xfe, 0, 0xa0, 0xc9, 0x0f, 0x57, 0xda),
    CLASS("USB", 0x36fc9e60, 0xc465, 0x11cf, 0x80, 0x56, 0x44, 0x45, 0x53, 0x54, 0, 0),
    CLASS("Image", 0x6bdd1fc6, 0x810f, 0x11d0, 0xbe, 0xc7, 8, 0, 0x2b, 0xe2, 9, 0x2f),
    CLASS("Volume", 0x71a27cdd, 0x812a, 0x11d0, 0xbe, 0xc7, 8, 0, 0x2b, 0xe2, 9, 0x2f),
    CLASS("Battery", 0x72631e54, 0x78a4, 0x11d0, 0xbc, 0xf7, 0, 0xaa, 0, 0xb7, 0xb3, 0x2a),
    CLASS("Bluetooth", 0xe0cbf06c, 0xcd8b, 0x4647, 0xbb, 0x8a, 0x26, 0x3b, 0x43, 0xf0, 0xf9, 0x74),
    CLASS("Processor", 0x50127dc3, 0x0f36, 0x415e, 0xa6, 0xcc, 0x4c, 0xb3, 0xbe, 0x91, 0x0b, 0x65),
};
#undef CLASS_CE
#undef CLASS

// An unknown name is no error. It has no class.
int WIN(SetupDiClassGuidsFromNameA, 16)
    SetupDiClassGuidsFromNameA(const char *name, void *list, u32 size, u32 *required) {
    if (!name || !required || (size && !list)) return inf_fail(87);
    *required = 0;
    for (unsigned i = 0; i < sizeof setup_classes / sizeof *setup_classes; ++i) {
        if (!inf_equal(name, setup_classes[i].name)) continue;
        *required = 1;
        if (!size) return inf_fail(122);
        __builtin_memcpy(list, &setup_classes[i].id, 16);
    }
    return 1;
}

int WIN(SetupDiClassGuidsFromNameW, 16)
    SetupDiClassGuidsFromNameW(const u16 *name, void *list, u32 size, u32 *required) {
    char text[INF_PATH] = "";
    // A name that does not fit or convert is unknown, like the empty one.
    if (name && !inf_ansi(name, text)) text[0] = 0;
    return SetupDiClassGuidsFromNameA(name ? text : NULL, list, size, required);
}
