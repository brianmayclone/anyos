// SPDX-License-Identifier: MIT
// Run twice on a disposable CoreFS volume. Exit 43 creates and checks both names.
// After a cold boot, exit 44 confirms the surviving name and removes it.
#include <stdint.h>
typedef uintptr_t H;
typedef const uint16_t *W;
#define API __declspec(dllimport)
API H CreateFileW(W, unsigned, unsigned, void *, unsigned, unsigned, H);
API int WriteFile(H, void *, unsigned, unsigned *, void *);
API int ReadFile(H, void *, unsigned, unsigned *, void *);
API int CloseHandle(H);
API int DeleteFileW(W);
API int CreateHardLinkW(W, W, void *);
API int GetFileInformationByHandle(H, void *);
API unsigned GetLastError(void);
API void ExitProcess(unsigned);
static int probe() {
    W a = L"C:\\Links\\a", b = L"C:\\Links\\b";
    unsigned bytes, n = 0;
    H y = CreateFileW(b, 0x80000000, 7, 0, 3, 0, 0);
    if (y != (H)-1) {
        if (!ReadFile(y, &n, 4, &bytes, 0) || bytes != 4 || n != 42)
            return 9;
        CloseHandle(y);
        return DeleteFileW(b) ? 44 : 10;
    }
    H x = CreateFileW(a, 0x40000000, 7, 0, 1, 0, 0);
    if (x == (H)-1)
        return 100 + GetLastError();
    n = 12;
    if (!WriteFile(x, &n, 4, &bytes, 0) || bytes != 4)
        return 2;
    CloseHandle(x);
    if (!CreateHardLinkW(b, a, 0))
        return 200 + GetLastError();
    y = CreateFileW(b, 0x40000000, 7, 0, 3, 0, 0);
    if (y == (H)-1)
        return 3;
    n = 42;
    if (!WriteFile(y, &n, 4, &bytes, 0) || bytes != 4)
        return 4;
    unsigned info[13], info2[13];
    if (!GetFileInformationByHandle(y, info) || info[10] != 2)
        return 5;
    CloseHandle(y);
    x = CreateFileW(a, 0x80000000, 7, 0, 3, 0, 0);
    if (!GetFileInformationByHandle(x, info2) || info[12] != info2[12] || !info[12])
        return 6;
    n = 0;
    if (!ReadFile(x, &n, 4, &bytes, 0) || bytes != 4 || n != 42)
        return 7;
    CloseHandle(x);
    return DeleteFileW(a) ? 43 : 8;
}
void start() { ExitProcess(probe()); }
