// SPDX-License-Identifier: MIT
// Check the complete name and content independently of 7-Zip exit codes.
#include <stdint.h>
#define API __declspec(dllimport)
API uintptr_t CreateFileW(const uint16_t *, unsigned, unsigned, void *, unsigned, unsigned, uintptr_t);
API int ReadFile(uintptr_t, void *, unsigned, unsigned *, void *);
API int CloseHandle(uintptr_t);
API __declspec(noreturn) void ExitProcess(unsigned);

void mainCRTStartup(void) {
    uintptr_t h = CreateFileW(L"C:\\final\\items\\files\\Grüße Welt.txt", 0x80000000u, 7, 0, 3, 0, 0);
    if (h == UINTPTR_MAX)
        ExitProcess(1);
    const unsigned char expected[] = {0x47, 0x72, 0xc3, 0xbc, 0xc3, 0x9f, 0x65};
    unsigned char buf[sizeof(expected) + 1];
    unsigned n = 0;
    if (!ReadFile(h, buf, sizeof(buf), &n, 0) || n != sizeof(expected) || !CloseHandle(h))
        ExitProcess(2);
    for (unsigned i = 0; i < n; ++i)
        if (buf[i] != expected[i])
            ExitProcess(3);
    ExitProcess(0);
}
