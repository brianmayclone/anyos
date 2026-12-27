// SPDX-License-Identifier: MIT
// 64-bit libraries that ask for an address below the one of programs: with
// relocations they move, without them or with an address that is no multiple
// of 64 KiB they are refused. Exit code 0, or the number of the line.
#include <stddef.h>
#include <stdint.h>
#ifdef LIBRARY
static int value = 40;
static int *volatile pointer = &value; // needs a relocation
__declspec(dllexport) int answer(void) { return *pointer + 2; }
int __stdcall start(void *a, unsigned b, void *c) { return a && (b || !c || c); }
#else
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t Handle;
API(Handle) LoadLibraryW(const wchar_t *);
API(int) FreeLibrary(Handle);
API(void *) GetProcAddress(Handle, const char *);
API(void) SetLastError(unsigned);
API(unsigned) GetLastError(void);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

void mainCRTStartup(void) {
    for (int round = 0; round < 3; ++round) {
        Handle moved = LoadLibraryW(L"C:\\low-moves.dll");
        CHECK(moved && moved != 0x800000);
        int (*answer)(void) = (int (*)(void))GetProcAddress(moved, "answer");
        CHECK(answer && answer() == 42);
        SetLastError(0);
        CHECK(!LoadLibraryW(L"C:\\low-fixed.dll") && GetLastError());
        SetLastError(0);
        CHECK(!LoadLibraryW(L"C:\\low-uneven.dll") && GetLastError());
        CHECK(FreeLibrary(moved));
    }
    ExitProcess(0);
}
#endif
