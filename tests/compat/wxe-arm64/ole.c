// SPDX-License-Identifier: MIT
#include <stdint.h>
#define I __declspec(dllimport)
I void ExitProcess(unsigned);
I unsigned CoInitializeEx(void *, unsigned);
I void CoUninitialize(void);
I unsigned CoCreateGuid(uint8_t *);
I unsigned StringFromCLSID(const uint8_t *, uint16_t **);
I unsigned CLSIDFromString(const uint16_t *, uint8_t *);
I void CoTaskMemFree(void *);
I void *CoTaskMemRealloc(void *, uintptr_t);
I void *GlobalAlloc(unsigned, uintptr_t);
I void *GlobalLock(void *);
I int GlobalUnlock(void *);
I void *GlobalFree(void *);
I unsigned CreateStreamOnHGlobal(void *, int, void **);
I unsigned GetHGlobalFromStream(void *, void **);

static unsigned test(void) {
    if (CoInitializeEx(0, 2) || CoInitializeEx(0, 2) != 1 ||
        CoInitializeEx(0, 0) != 0x80010106u) return 10;
    uint8_t a[16], b[16];
    if (CoCreateGuid(a) || a[7] >> 4 != 4 || a[8] >> 6 != 2) return 11;
    uint16_t *text = 0;
    if (StringFromCLSID(a, &text) || !text || text[0] != '{' || text[38]) return 12;
    text = CoTaskMemRealloc(text, 128);
    if (!text || CLSIDFromString(text, b)) return 13;
    for (unsigned i = 0; i < 16; ++i) if (a[i] != b[i]) return 14;
    CoTaskMemFree(text);
    void *block = GlobalAlloc(2, 8), *handle = 0, *stream = 0;
    uint8_t *bytes = GlobalLock(block);
    if (!bytes) return 15;
    bytes[0] = 123;
    GlobalUnlock(block);
    if (CreateStreamOnHGlobal(block, 0, &stream) || !stream ||
        GetHGlobalFromStream(stream, &handle) || handle != block) return 16;
    void **vt = *(void ***)stream;
    unsigned got = 0;
    typedef unsigned (*Read)(void *, void *, unsigned, unsigned *);
    typedef unsigned (*Release)(void *);
    if (((Read)vt[3])(stream, b, 1, &got) || got != 1 || b[0] != 123) return 17;
    if (((Release)vt[2])(stream) || GlobalFree(block)) return 18;
    CoUninitialize();
    CoUninitialize();
    return 42;
}
void mainCRTStartup(void) { ExitProcess(test()); }
