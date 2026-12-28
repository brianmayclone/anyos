// SPDX-License-Identifier: MIT
// What programs hear when the drive is full: WriteFile and CopyFile fail with
// ERROR_DISK_FULL (112), an unfinished copy leaves no file, and after room is
// made everything works again. Fills drive C:, so run it on a throwaway disk.
// The exit code is the number of the failed check, 0 for success.
typedef unsigned U;
typedef unsigned short W;
typedef void *H;
#define API __declspec(dllimport) __stdcall
API H CreateFileW(const W *, U, U, void *, U, U, H);
API int CloseHandle(H);
API int WriteFile(H, const void *, U, U *, void *);
API int SetFilePointerEx(H, long long, long long *, U);
API int SetEndOfFile(H);
API int CopyFileW(const W *, const W *, int);
API int DeleteFileW(const W *);
API U GetFileAttributesW(const W *);
API U GetLastError(void);
API void ExitProcess(U);

#define BAD ((H)(long long)-1)
#define CHECK(n, ok) do { if (!(ok)) finish(n); } while (0)
static const W source[] = L"C:\\Windows\\Temp\\full-source.bin", copy[] = L"C:\\Windows\\Temp\\full-copy.bin";
static W filler[] = L"C:\\Windows\\Temp\\full-00.bin";
static unsigned char block[65536];

static const W *name(U n) {
    filler[21] = (W)('0' + n / 10);
    filler[22] = (W)('0' + n % 10);
    return filler;
}

static void finish(U code) {
    for (U n = 0; n < 60; n++) DeleteFileW(name(n));
    DeleteFileW(source);
    DeleteFileW(copy);
    ExitProcess(code);
}

static H make(const W *path) { return CreateFileW(path, 0x40000000, 0, 0, 2, 0x80, 0); }

void mainCRTStartup(void) {
    U done = 0, error = 0;
    H h = make(source);
    CHECK(1, h != BAD);
    for (U n = 0; n < 64; n++) CHECK(2, WriteFile(h, block, sizeof block, &done, 0) && done == sizeof block);
    CHECK(3, CloseHandle(h));

    // Large files first, then what is left in ever smaller ones.
    U files = 0;
    for (long long size = 1ll << 36; size >= 65536 && files < 58; ) {
        h = make(name(files));
        if (h == BAD) break;
        int fits = SetFilePointerEx(h, size, 0, 0) && SetEndOfFile(h);
        CloseHandle(h);
        if (fits) files++;
        else { DeleteFileW(name(files)); size >>= 1; }
    }
    CHECK(10, files != 0);
    h = make(name(59));
    CHECK(11, h != BAD);
    for (U n = 0; n < 4096 && !error; n++)
        if (!WriteFile(h, block, sizeof block, &done, 0)) error = GetLastError();
    CHECK(12, error == 112);
    CloseHandle(h);

    CHECK(20, !CopyFileW(source, copy, 0) && GetLastError() == 112);
    CHECK(21, GetFileAttributesW(copy) == ~0u);

    for (U n = 0; n < 60; n++) DeleteFileW(name(n));
    CHECK(30, CopyFileW(source, copy, 0) && GetFileAttributesW(copy) != ~0u);
    finish(0);
}
