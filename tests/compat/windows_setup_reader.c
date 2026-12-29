// SPDX-License-Identifier: MIT
// Run both directory-access services as root first. Start this reader
// with a different, ordinary account after booting the same disk.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
H API CreateFileW(const W *, U, U, void *, U, U, H);
int API ReadFile(H, void *, U, U *, void *);
int API CloseHandle(H);
U API GetLastError(void);
__declspec(noreturn) void API ExitProcess(U);

static int denied(const W *path, U access) {
    H h = CreateFileW(path, access, 0, 0, 3, 0, 0);
    if (h == (H)-1) return GetLastError() == 5;
    CloseHandle(h);
    return 0;
}

static U check(const W *shared, const W *private) {
    H h = CreateFileW(shared, 0x80000000, 0, 0, 3, 0, 0);
    if (h == (H)-1) return 16;
    char c = 0;
    U n = 0;
    int ok = ReadFile(h, &c, 1, &n, 0);
    if (!CloseHandle(h) || !ok || n != 1 || c != 'R') return 32;
    U errors = 0;
    if (!denied(shared, 0x40000000)) errors |= 1;
    if (!denied(private, 0x80000000)) errors |= 2;
    if (!denied(private, 0x40000000)) errors |= 4;
    return errors;
}

#define CHECK(bits) check(L"C:\\WXEDirs" bits L"Read\\sample.txt", L"C:\\WXEDirs" bits L"Private\\sample.txt")
void mainCRTStartup(void) {
    U x86 = CHECK(L"32");
    U x64 = CHECK(L"64");
    ExitProcess(x86 | (x64 << 8));
}
