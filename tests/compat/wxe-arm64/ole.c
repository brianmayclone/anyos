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
    CoUninitialize();
    CoUninitialize();
    return 42;
}
void mainCRTStartup(void) { ExitProcess(test()); }
