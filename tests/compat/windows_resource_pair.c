// SPDX-License-Identifier: MIT
// Two libraries with nothing but resources were linked for the same address,
// as the texts of a program for its parts. Without fixups to apply the second
// one still moves. Exit 0 or the failing line.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
API(uintptr_t) CreateFileW(const uint16_t *, uint32_t, uint32_t, void *, uint32_t, uint32_t, uintptr_t);
API(int) WriteFile(uintptr_t, const void *, uint32_t, uint32_t *, void *);
API(int) CloseHandle(uintptr_t);
API(int) DeleteFileW(const uint16_t *);
API(uintptr_t) LoadLibraryW(const uint16_t *);
API(int) FreeLibrary(uintptr_t);
API(int) LoadStringW(uintptr_t, uint32_t, uint16_t *, int);
API(void) ExitProcess(uint32_t);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
extern const uint8_t texts[], texts_end[];

static uintptr_t load(const uint16_t *path) {
    uint32_t size = (uint32_t)(texts_end - texts), done = 0;
    uintptr_t file = CreateFileW(path, 0x40000000, 0, 0, 2, 0, 0);
    CHECK(file != UINTPTR_MAX && WriteFile(file, texts, size, &done, 0) && done == size && CloseHandle(file));
    return LoadLibraryW(path);
}
void mainCRTStartup(void) {
    static const uint16_t first[] = L"C:\\wxe-pair-1.dll", second[] = L"C:\\wxe-pair-2.dll";
    uint16_t text[16];
    uintptr_t one = load(first), two = load(second);
    CHECK(one);
    CHECK(two && one != two);
    CHECK(LoadStringW(one, 5, text, 16) == 5 && text[0] == 'h' && text[4] == 'o');
    CHECK(LoadStringW(two, 5, text, 16) == 5 && text[0] == 'h' && text[4] == 'o');
    CHECK(FreeLibrary(two) && FreeLibrary(one) && DeleteFileW(first) && DeleteFileW(second));
    ExitProcess(0);
}
