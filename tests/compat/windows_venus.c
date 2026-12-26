// SPDX-License-Identifier: MIT
// Protocol, renderer, physical adapters and process context. Build with -DEXPECT_VENUS=1 for Venus enabled.
#ifndef EXPECT_VENUS
#define EXPECT_VENUS 0
#endif
#ifndef EXPECT_RENDERER
#define EXPECT_RENDERER EXPECT_VENUS
#endif
#define IMPORT __declspec(dllimport)
IMPORT unsigned WxeVenusCaps(unsigned *, unsigned);
IMPORT unsigned WxeVenusOpen(void);
IMPORT unsigned WxeVenusTestQueue(unsigned);
IMPORT void *WxeVenusMap(unsigned, unsigned *);
IMPORT unsigned WxeVenusControl(const unsigned *, unsigned);
IMPORT unsigned WxeVenusDevices(unsigned *, unsigned);
IMPORT unsigned WxeVenusInstanceVersion(void);
IMPORT void *GetStdHandle(unsigned);
IMPORT int WriteFile(void *, const char *, unsigned, unsigned *, void *);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);

void mainCRTStartup(void) {
    unsigned a[65], b[64];
    for (unsigned i = 0; i < 65; ++i) a[i] = 0xabcdef01;
    if (WxeVenusCaps(a, 252) || WxeVenusCaps(a, 260) || WxeVenusCaps(0, 256))
        ExitProcess(1);
    for (unsigned i = 0; i < 65; ++i)
        if (a[i] != 0xabcdef01) ExitProcess(2);
    unsigned bytes = WxeVenusCaps(a, 256);
    if (bytes > 256 || bytes % 4 || (bytes && bytes < 16) || WxeVenusCaps(b, 256) != bytes)
        ExitProcess(3);
    for (unsigned i = 0; i < bytes / 4; ++i)
        if (a[i] != b[i]) ExitProcess(4);
    for (unsigned i = bytes / 4; i < 65; ++i)
        if (a[i] != 0xabcdef01) ExitProcess(5);
    unsigned version = WxeVenusInstanceVersion();
    char text[] = "VENUS bytes=00000000 wire=00000000 xml=00000000 version=00000000\n";
    unsigned fields[] = { bytes, bytes ? a[0] : 0, bytes ? a[1] : 0, version };
    unsigned offsets[] = { 12, 26, 39, 56 };
    for (unsigned i = 0; i < 4; ++i)
        for (unsigned j = 0; j < 8; ++j)
            text[offsets[i] + j] = "0123456789abcdef"[(fields[i] >> (28 - j * 4)) & 15];
    unsigned written = 0;
    WriteFile(GetStdHandle(-11), text, sizeof(text) - 1, &written, 0);
    if (!!bytes != EXPECT_VENUS) ExitProcess(6);
    for (unsigned i = 0; i < 4; ++i)
        if (WxeVenusOpen() != EXPECT_RENDERER) ExitProcess(7);
    if (!!version != EXPECT_RENDERER || version != WxeVenusInstanceVersion()) ExitProcess(8);
    if (WxeVenusDevices(a, 252) || WxeVenusDevices(0, 256)) ExitProcess(9);
    unsigned n = WxeVenusDevices(a, 256);
    if (n > 256 || n % 16 || WxeVenusDevices(b, 256) != n || !!n != EXPECT_RENDERER)
        ExitProcess(10);
    for (unsigned i = 0; i < n / 4; ++i)
        if (a[i] != b[i]) ExitProcess(11);
    for (unsigned i = 0; i < n / 4; i += 4) {
        char info[] = "VENUS api=00000000 vendor=00000000 device=00000000 type=00000000\n";
        unsigned pos[] = { 10, 26, 42, 56 };
        if ((a[i] >> 22) != 1 || a[i + 3] > 4) ExitProcess(12);
        for (unsigned k = 0; k < 4; ++k)
            for (unsigned j = 0; j < 8; ++j)
                info[pos[k] + j] = "0123456789abcdef"[(a[i+k] >> (28 - j * 4)) & 15];
        WriteFile(GetStdHandle(-11), info, sizeof(info)-1, &written, 0);
    }
    if (WxeVenusTestQueue(n / 16) || WxeVenusTestQueue(~0u)) ExitProcess(13);
    if (n && (!WxeVenusTestQueue(0) || !WxeVenusTestQueue(0))) ExitProcess(14);
    unsigned id = 0, id2 = 0;
    if (WxeVenusMap(0, &id) || WxeVenusMap(4194305, &id) || WxeVenusMap(4096, 0) || id)
        ExitProcess(15);
    volatile unsigned *first = WxeVenusMap(8192, &id);
    if (!!first != EXPECT_RENDERER || !!id != EXPECT_RENDERER) ExitProcess(16);
    if (first) {
        volatile unsigned *second = WxeVenusMap(1, &id2);
        if (!second || !id2 || id == id2 || first == second) ExitProcess(17);
        if (first[0] || first[2047] || second[0]) ExitProcess(18);
        first[0] = 123;
        first[2047] = 456;
        second[0] = 789;
        if (first[0] != 123 || first[2047] != 456 || second[0] != 789) ExitProcess(19);
    }
    static unsigned packet[35] = { 188, 0, 1, 0, 1, 0, 1000384000, 1, 0, 1000384006,
        0, 0, 1, 0, 0, 0, 0, 4292, 0, 1000000, 0, 0, 0, 64, 0, 128, 0, 192, 0,
        4096, 0, 4288, 0, 4, 0 };
    if (WxeVenusControl(0, 16) || WxeVenusControl(packet, 139) ||
        WxeVenusControl(packet, 144) || WxeVenusControl(packet, 140)) ExitProcess(20);
    packet[14] = id2; // The requested ring exceeds the second buffer.
    if (WxeVenusControl(packet, 140)) ExitProcess(21);
    packet[0] = 189;
    if (WxeVenusControl(packet, 16)) ExitProcess(22);
    // One program has 64 command rings. The next one is refused, and a ring
    // that is given back can be made again. The end of the program frees the
    // rest: a second run finds all of them.
    unsigned ring[65];
    for (unsigned i = 0; n && i < 65; ++i) {
        if (!WxeVenusMap(8192, ring + i)) ExitProcess(23);
        packet[0] = 188, packet[2] = 100 + i, packet[14] = ring[i];
        if (!!WxeVenusControl(packet, 140) != (i < 64)) ExitProcess(24);
    }
    if (n) {
        packet[0] = 189, packet[2] = 100;
        if (!WxeVenusControl(packet, 16) || WxeVenusControl(packet, 16)) ExitProcess(25);
        packet[0] = 188, packet[2] = 164;
        if (!WxeVenusControl(packet, 140)) ExitProcess(26);
    }
    ExitProcess(0);
}
