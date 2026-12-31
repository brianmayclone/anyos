// SPDX-License-Identifier: MIT
// WinSCard on a computer without a smart card service: the codes that programs
// expect then. Exit 0 or the failing line.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
__declspec(noreturn) API(void) ExitProcess(U);
API(U) SCardEstablishContext(U, const void *, const void *, uintptr_t *);
API(U) SCardReleaseContext(uintptr_t);
API(U) SCardListReadersW(uintptr_t, const uint16_t *, uint16_t *, U *);
API(uintptr_t) GetModuleHandleW(const uint16_t *);
API(void *) GetProcAddress(uintptr_t, const char *);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
void mainCRTStartup(void) {
    uintptr_t context = 5;
    U count = 5;
    CHECK(SCardEstablishContext(2, 0, 0, &context) == 0x8010001d && !context); // SCARD_E_NO_SERVICE
    CHECK(SCardEstablishContext(2, 0, 0, 0) == 0x80100004);
    CHECK(SCardReleaseContext(0) == 6);
    CHECK(SCardListReadersW(0, 0, 0, &count) == 0x8010002e && !count); // SCARD_E_NO_READERS_AVAILABLE
    const U *t1 = GetProcAddress(GetModuleHandleW(u"winscard.dll"), "g_rgSCardT1Pci");
    CHECK(t1 && t1[0] == 2 && t1[1] == 8);
    ExitProcess(0);
}
