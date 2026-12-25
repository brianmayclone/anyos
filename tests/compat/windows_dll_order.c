// SPDX-License-Identifier: MIT
// The program's own copy of a library comes before the one in the system
// directory. Build one library per PLACE and name: place 2 lies beside the
// program, place 1 in System32 (SysWOW64 for 32 bits). wxe-only.dll exists
// only in the system directory.
#include <stdint.h>
#define API __declspec(dllimport)
#ifdef PLACE
API unsigned __stdcall GetCurrentProcessId(void);
static unsigned process;
int __stdcall DllMain(uintptr_t module, unsigned reason, void *reserved) {
    (void)module, (void)reserved;
    if (reason == 1) process = GetCurrentProcessId();
    return 1;
}
__declspec(dllexport) unsigned place(void) { return process ? PLACE : 0; }
#else
API unsigned place(void); // wxe-order.dll
API uintptr_t __stdcall LoadLibraryW(const uint16_t *);
API uintptr_t __stdcall LoadLibraryExW(const uint16_t *, uintptr_t, unsigned);
API void *__stdcall GetProcAddress(uintptr_t, const char *);
API int __stdcall FreeLibrary(uintptr_t);
API __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
#ifdef _WIN64
static unsigned ask(uintptr_t library) {
    unsigned (*where)(void) = library ? (unsigned (*)(void))GetProcAddress(library, "place") : 0;
    return where ? where() : 9;
}
#endif
void mainCRTStartup(void) {
    CHECK(place() == 2);
#ifdef _WIN64
    uintptr_t library = LoadLibraryW(L"wxe-late.dll");
    CHECK(ask(library) == 2 && FreeLibrary(library));
    CHECK(ask(LoadLibraryW(L"wxe-only.dll")) == 1);
    // LOAD_LIBRARY_SEARCH_SYSTEM32 leaves the program's directory out.
    CHECK(ask(LoadLibraryExW(L"wxe-third.dll", 0, 0x800)) == 1);
#endif
    ExitProcess(0);
}
#endif
