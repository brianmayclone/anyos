// SPDX-License-Identifier: MIT
#include <stdint.h>
#define I __declspec(dllimport)
I void ExitProcess(unsigned);
I unsigned RoInitialize(unsigned);
I void RoUninitialize(void);
I unsigned CoGetApartmentType(int *, int *);
I unsigned WindowsCreateString(const uint16_t *, unsigned, void **);
I unsigned WindowsDuplicateString(void *, void **);
I unsigned WindowsDeleteString(void *);
I const uint16_t *WindowsGetStringRawBuffer(void *, unsigned *);
static unsigned test(void) {
    int t, q;
    if (RoInitialize(1) || CoGetApartmentType(&t, &q) || t != 1) return 11;
    void *s = 0, *copy = 0;
    if (WindowsCreateString(L"a\0z", 3, &s) || WindowsDuplicateString(s, &copy)
        || WindowsDeleteString(s)) return 12;
    unsigned n;
    const uint16_t *raw = WindowsGetStringRawBuffer(copy, &n);
    if (!raw || n != 3 || raw[0] != 'a' || raw[1] || raw[2] != 'z' || raw[3]) return 13;
    if (WindowsDeleteString(copy)) return 14;
    RoUninitialize();
    return 42;
}
void mainCRTStartup(void) { ExitProcess(test()); }
