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
    ExitProcess(0);
}
