// SPDX-License-Identifier: MIT
// A library with nothing but resources, linked for x86, loads into a process
// of either width without any flags. One with code does not.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
API(uintptr_t) LoadLibraryW(const uint16_t *);
API(uintptr_t) FindResourceW(uintptr_t, const uint16_t *, const uint16_t *);
API(uintptr_t) LoadResource(uintptr_t, uintptr_t);
API(uint32_t) SizeofResource(uintptr_t, uintptr_t);
API(int) FreeLibrary(uintptr_t);
API(int) LoadStringW(uintptr_t, uint32_t, uint16_t *, int);
API(void) ExitProcess(uint32_t);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
void mainCRTStartup(void) {
    uint16_t text[16];
    uintptr_t library = LoadLibraryW(L"C:\\windows\\system32\\wxe-texts.dll");
    CHECK(library && !(library & 3));
    CHECK(LoadStringW(library, 5, text, 16) == 5 && text[0] == 'h' && text[4] == 'o' && !text[5]);
    uintptr_t raw = FindResourceW(library, (void *)7, (void *)10);
    CHECK(raw && SizeofResource(library, raw) == 4 && *(const uint32_t *)LoadResource(library, raw) == 0x64636261);
    CHECK(FreeLibrary(library));
    library = LoadLibraryW(L"C:\\windows\\system32\\wxe-code.dll");
    CHECK(sizeof(void *) == 4 ? library != 0 : !library);
    ExitProcess(0);
}
