// SPDX-License-Identifier: MIT
// Disposable overlay only. Attempts to delete the service samples.
// Run both directory-access services as root first. Start this reader
// with a different, ordinary account after booting the same disk.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
H API CreateFileW(const W *, U, U, void *, U, U, H);
int API ReadFile(H, void *, U, U *, void *);
int API DeleteFileW(const W *);
int API CloseHandle(H);
U API GetLastError(void);
__declspec(noreturn) void API ExitProcess(U);

typedef struct {
    U attributes, times[6], high, low, reserved[2];
    W name[260], other[14];
} Find;
H API FindFirstFileW(const W *, Find *);
int API FindNextFileW(H, Find *);
int API FindClose(H);

static U listing(const W *shared, const W *private) {
    Find data;
    H h = FindFirstFileW(shared, &data);
    U errors = 0;
    if (h == (H)-1) {
        errors |= 512;
    } else {
        static const W name[] = L"sample.txt";
        for (U i = 0; i < sizeof name / sizeof *name; ++i)
            if (data.name[i] != name[i]) errors |= 512;
        if ((data.attributes & 0x10) || data.high || data.low != 1) errors |= 512;
        if (FindNextFileW(h, &data) || GetLastError() != 18) errors |= 1024;
        if (!FindClose(h)) errors |= 1024;
    }
    h = FindFirstFileW(private, &data);
    if (h != (H)-1) {
        FindClose(h);
        errors |= 2048;
    } else if (GetLastError() != 5) {
        errors |= 2048;
    }
    return errors;
}

static int denied(const W *path, U access, U disposition) {
    H h = CreateFileW(path, access, 0, 0, disposition, 0, 0);
    if (h == (H)-1) return GetLastError() == 5;
    CloseHandle(h);
    return 0;
}

static U check(const W *shared, const W *private, const W *newShared, const W *newPrivate) {
    H h = CreateFileW(shared, 0x80000000, 0, 0, 3, 0, 0);
    if (h == (H)-1) return 16;
    char c = 0;
    U n = 0;
    int ok = ReadFile(h, &c, 1, &n, 0);
    if (!CloseHandle(h) || !ok || n != 1 || c != 'R') return 32;
    U errors = 0;
    if (!denied(shared, 0x40000000, 3)) errors |= 1;
    if (!denied(private, 0x80000000, 3)) errors |= 2;
    if (!denied(private, 0x40000000, 3)) errors |= 4;
    // CREATE_NEW must fail even though the file name is unused.
    if (!denied(newShared, 0x40000000, 1)) errors |= 8;
    if (!denied(newPrivate, 0x40000000, 1)) errors |= 64;
    if (DeleteFileW(shared) || GetLastError() != 5) errors |= 128;
    if (DeleteFileW(private) || GetLastError() != 5) errors |= 256;
    return errors;
}

#define DIR(bits) L"C:\\WXEDirs" bits
#define LIST(bits) listing(DIR(bits) L"Read\\*.txt", DIR(bits) L"Private\\*.txt")
#define CHECK(bits) check(DIR(bits) L"Read\\sample.txt", DIR(bits) L"Private\\sample.txt", \
                          DIR(bits) L"Read\\new.txt", DIR(bits) L"Private\\new.txt")
void mainCRTStartup(void) {
    U x86 = LIST(L"32");
    U x64 = LIST(L"64");
    x86 |= CHECK(L"32");
    x64 |= CHECK(L"64");
    ExitProcess(x86 | (x64 << 16));
}
