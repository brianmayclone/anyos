// SPDX-License-Identifier: MIT
// AddDllDirectory: a directory outside the one of the program is searched for
// libraries until its cookie is given back. A loaded one is found by its name. Exit 0 or the failing line.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
API(uintptr_t) CreateFileW(const uint16_t *, uint32_t, uint32_t, void *, uint32_t, uint32_t, uintptr_t);
API(int) WriteFile(uintptr_t, const void *, uint32_t, uint32_t *, void *);
API(int) CloseHandle(uintptr_t);
API(int) DeleteFileW(const uint16_t *);
API(int) CreateDirectoryW(const uint16_t *, void *);
API(int) RemoveDirectoryW(const uint16_t *);
API(uint32_t) GetLastError(void);
API(uintptr_t) LoadLibraryExW(const uint16_t *, uintptr_t, uint32_t);
API(void *) AddDllDirectory(const uint16_t *);
API(int) RemoveDllDirectory(void *);
API(int) FreeLibrary(uintptr_t);
API(void) ExitProcess(uint32_t);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
extern const uint8_t texts[], texts_end[];
enum { USER = 0x400, SYSTEM = 0x800, DEFAULT = 0x1000 };

static void put(const uint16_t *path) {
    uint32_t size = (uint32_t)(texts_end - texts), done = 0;
    uintptr_t file = CreateFileW(path, 0x40000000, 0, 0, 2, 0, 0);
    CHECK(file != UINTPTR_MAX && WriteFile(file, texts, size, &done, 0) && done == size && CloseHandle(file));
}
void mainCRTStartup(void) {
    static const uint16_t folder[] = L"C:\\wxe-added", name[] = L"wxe-one.dll", late[] = L"wxe-two.dll",
        path[] = L"C:\\wxe-added\\wxe-one.dll", other[] = L"C:\\wxe-added\\wxe-two.dll";
    CreateDirectoryW(folder, 0);
    put(path);
    put(other);
    CHECK(!LoadLibraryExW(name, 0, DEFAULT) && GetLastError() == 126);
    CHECK(!AddDllDirectory(L"wxe-added") && GetLastError() == 87);
    CHECK(!AddDllDirectory(L"C:\\wxe-none") && GetLastError() == 2);
    void *cookie = AddDllDirectory(folder);
    CHECK(cookie);
    CHECK(!LoadLibraryExW(name, 0, SYSTEM) && GetLastError() == 126);
    uintptr_t library = LoadLibraryExW(name, 0, DEFAULT);
    CHECK(library && FreeLibrary(library));
    library = LoadLibraryExW(name, 0, USER | SYSTEM);
    CHECK(library && FreeLibrary(library));
    CHECK(RemoveDllDirectory(cookie) && !RemoveDllDirectory(cookie) && GetLastError() == 87);
    CHECK(!LoadLibraryExW(late, 0, DEFAULT) && GetLastError() == 126);
    // Once loaded, it answers to its name wherever the search goes.
    library = LoadLibraryExW(other, 0, 0);
    CHECK(library && LoadLibraryExW(late, 0, SYSTEM) == library && LoadLibraryExW(late, 0, DEFAULT) == library);
    CHECK(FreeLibrary(library) && FreeLibrary(library) && FreeLibrary(library));
    CHECK(DeleteFileW(path) && DeleteFileW(other) && RemoveDirectoryW(folder));
    ExitProcess(0);
}
