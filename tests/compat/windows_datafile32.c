// SPDX-License-Identifier: MIT
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
API void ExitProcess(unsigned);

#ifdef SIDECAR
int __stdcall DllMain(unsigned base, unsigned reason, void *reserved) {
    (void)base;
    (void)reason;
    (void)reserved;
    ExitProcess(90);
    return 0;
}
#else
API unsigned LoadLibraryExA(const char *, unsigned, unsigned);
API unsigned LoadLibraryExW(const uint16_t *, unsigned, unsigned);
API unsigned GetModuleHandleW(const uint16_t *);
API void *GetProcAddress(unsigned, const char *);
API unsigned FindResourceW(unsigned, const uint16_t *, const uint16_t *);
API unsigned SizeofResource(unsigned, unsigned);
API unsigned LoadResource(unsigned, unsigned);
API const uint16_t *LockResource(unsigned);
API int FreeLibrary(unsigned);

static void check(unsigned module, unsigned code) {
    if (!module) ExitProcess(code);
    if (GetModuleHandleW(L"side32.dll")) ExitProcess(code + 1);
    if (GetProcAddress(module, "Entry")) ExitProcess(code + 2);
    unsigned info = FindResourceW(module, (const uint16_t *)1, (const uint16_t *)16);
    if (!info || SizeofResource(module, info) < 56) ExitProcess(code + 3);
    const uint16_t *v = LockResource(LoadResource(module, info));
    // VS_VERSION_INFO starts with a 40-byte header and key, then VS_FIXEDFILEINFO.
    if (!v || v[20] != 0x04bd || v[21] != 0xfeef ||
        v[24] != 8 || v[25] != 7 || v[26] != 10 || v[27] != 9)
        ExitProcess(code + 4);
    if (!FreeLibrary(module)) ExitProcess(code + 5);
}

void mainCRTStartup(void) {
    // LOAD_LIBRARY_AS_DATAFILE with and without LOAD_WITH_ALTERED_SEARCH_PATH.
    check(LoadLibraryExA("C:\\game\\side32.dll", 0, 0xA), 10);
    check(LoadLibraryExW(L"C:\\game\\side32.dll", 0, 2), 20);
    ExitProcess(0);
}
#endif
