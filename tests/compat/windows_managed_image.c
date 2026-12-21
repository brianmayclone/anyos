// SPDX-License-Identifier: MIT
// Copy managed, required, broken and native fixtures to C:\managed first.
#include <stdint.h>
typedef uintptr_t P;
typedef uint32_t U;
typedef struct { P base, allocation; U initial; P size; U state, protection, kind; } Info;
#define API __declspec(dllimport)
API void *LoadLibraryW(const uint16_t *);
API P VirtualQuery(const void *, Info *, P);
API int FreeLibrary(void *);
API __declspec(noreturn) void ExitProcess(U);

void mainCRTStartup(void) {
    if (LoadLibraryW(L"C:\\managed\\required.exe")) ExitProcess(1);
    if (LoadLibraryW(L"C:\\managed\\broken.exe")) ExitProcess(2);
    if (LoadLibraryW(L"C:\\managed\\native.exe")) ExitProcess(3);
    const uint16_t *path = L"C:\\managed\\managed.exe";
    unsigned char *image = LoadLibraryW(path);
    if (!image || (P)image % 65536 || *(uint16_t *)image != 0x5a4d) ExitProcess(4);
    U pe = *(U *)(image + 60);
    U cli = *(U *)(image + pe + 24 + 96 + 14 * 8);
    U metadata = *(U *)(image + cli + 8);
    if (*(U *)(image + metadata) != 0x424a5342) ExitProcess(5);
    Info info;
    if (VirtualQuery(image + metadata, &info, sizeof info) != sizeof info ||
        info.allocation != (P)image || info.protection != 2 || info.state != 0x1000 ||
        info.kind != 0x1000000) ExitProcess(6);
    if (LoadLibraryW(path) != image || !FreeLibrary(image) || !FreeLibrary(image)) ExitProcess(7);
    ExitProcess(0);
}
