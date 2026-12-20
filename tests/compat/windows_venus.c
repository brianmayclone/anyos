// SPDX-License-Identifier: MIT
// Read-only protocol query. Build with -DEXPECT_VENUS=1 for Venus enabled.
#ifndef EXPECT_VENUS
#define EXPECT_VENUS 0
#endif
#define IMPORT __declspec(dllimport)
IMPORT unsigned WxeVenusCaps(unsigned *, unsigned);
IMPORT unsigned WxeVenusOpen(void);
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
    char text[] = "VENUS bytes=00000000 wire=00000000 xml=00000000\n";
    unsigned fields[] = { bytes, bytes ? a[0] : 0, bytes ? a[1] : 0 };
    unsigned offsets[] = { 12, 26, 39 };
    for (unsigned i = 0; i < 3; ++i)
        for (unsigned j = 0; j < 8; ++j)
            text[offsets[i] + j] = "0123456789abcdef"[(fields[i] >> (28 - j * 4)) & 15];
    unsigned written = 0;
    WriteFile(GetStdHandle(-11), text, sizeof(text) - 1, &written, 0);
    if (!!bytes != EXPECT_VENUS) ExitProcess(6);
    for (unsigned i = 0; i < 4; ++i)
        if (WxeVenusOpen() != EXPECT_VENUS) ExitProcess(7);
    ExitProcess(0);
}
