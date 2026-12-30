// SPDX-License-Identifier: MIT
// A program loaded as a library, and its file mapped with the protection that
// runtimes ask for. Needs no input. The exit code is the line of the first
// failed check.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(U);
API(U) GetLastError(void);
API(U) GetModuleFileNameW(H, W *, U);
API(H) GetModuleHandleW(const W *);
API(int) CopyFileW(const W *, const W *, int);
API(int) DeleteFileW(const W *);
API(uint8_t *) LoadLibraryW(const W *);
API(int) FreeLibrary(void *);
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
API(H) CreateFileMappingW(H, void *, U, U, U, const W *);
API(uint8_t *) MapViewOfFile(H, U, U, U, size_t);
API(int) UnmapViewOfFile(const void *);
API(int) CloseHandle(H);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define COPY L"C:\\program-library.dll"
int runs; // The second image has its own and must not get this far.
void start(void) {
    W self[260];
    if (runs++) ExitProcess(__LINE__);
    CHECK(GetModuleFileNameW(0, self, 260) && CopyFileW(self, COPY, 0));

    H file = CreateFileW(COPY, 0x80000000, 1, 0, 3, 0, 0);
    CHECK(file != (H)-1);
    H section = CreateFileMappingW(file, 0, 0x20, 0, 0, 0); // PAGE_EXECUTE_READ
    CHECK(section);
    uint8_t *view = MapViewOfFile(section, 4, 0, 0, 0);
    CHECK(view && view[0] == 'M' && view[1] == 'Z' && !MapViewOfFile(section, 2, 0, 0, 0));
    CHECK(UnmapViewOfFile(view) && CloseHandle(section) && CloseHandle(file));

    uint8_t *image = LoadLibraryW(COPY);
    CHECK(image && (H)image != GetModuleHandleW(0) && image[0] == 'M' && image[1] == 'Z');
    CHECK(GetModuleHandleW(L"program-library.dll") == (H)image);
    const int *other = (const int *)(image + ((uint8_t *)&runs - (uint8_t *)GetModuleHandleW(0)));
    CHECK(runs == 1 && *other == 0);
    CHECK(FreeLibrary(image) && DeleteFileW(COPY));
    ExitProcess(0);
}
