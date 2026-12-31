// SPDX-License-Identifier: MIT
// GetPerAdapterInfo for the first network card, and the API set of COM by its
// name. Exit 0 or the failing line.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef uintptr_t H;
__declspec(noreturn) API(void) ExitProcess(U);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
API(H) LoadLibraryW(const uint16_t *);
API(void *) GetProcAddress(H, const char *);
API(U) GetAdaptersInfo(void *, U *);
API(U) GetPerAdapterInfo(U, void *, U *);
static _Alignas(8) unsigned char cards[16384];

void mainCRTStartup(void) {
    U size = sizeof cards, need = 0;
    CHECK(!GetAdaptersInfo(cards, &size));
    U index = *(U *)(cards + (sizeof(void *) == 4 ? 412 : 416));
    struct { U on[2]; void *current, *next; char address[16], mask[16]; U context; } info;
    CHECK(GetPerAdapterInfo(index, 0, &need) == 111 && need >= (sizeof(void *) == 4 ? 52 : 64));
    size = sizeof info;
    CHECK(need <= size && !GetPerAdapterInfo(index, &info, &size) && info.on[0] < 2 && info.on[1] < 2 && !info.next);
    CHECK(info.address[0] >= '0' && info.address[0] <= '9');
    CHECK(GetPerAdapterInfo(index + 1000, &info, &size));
    H com = LoadLibraryW(u"api-ms-win-core-com-l1-1-0.dll");
    CHECK(com && GetProcAddress(com, "CoTaskMemAlloc") && GetProcAddress(com, "CoCreateInstance"));
    ExitProcess(0);
}
