// SPDX-License-Identifier: MIT
// CreateFile: read-only, hidden and system belong to a new file only, and
// CREATE_ALWAYS replaces neither a read-only nor silently a hidden file.
// The exit code is the failed line.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t H;
typedef uint32_t U;
API(__declspec(noreturn) void) ExitProcess(U);
API(H) CreateFileW(const wchar_t *, U, U, void *, U, U, H);
API(H) CreateFileA(const char *, U, U, void *, U, U, H);
API(int) WriteFile(H, const void *, U, U *, void *);
API(U) GetFileSize(H, U *);
API(int) CloseHandle(H);
API(U) GetFileAttributesW(const wchar_t *);
API(int) SetFileAttributesW(const wchar_t *, U);
API(int) DeleteFileW(const wchar_t *);
API(U) GetLastError(void);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define FILE_W L"C:\\wxe-marks.txt"
enum { NEW = 1, ALWAYS, EXISTING, OPEN_OR_NEW, READ_ONLY = 1, HIDDEN = 2, SYSTEM = 4, NORMAL = 0x80 };
static const H NONE = (H)-1;
static H make(U how, U attributes) { return CreateFileW(FILE_W, 0x40000000, 3, 0, how, attributes, 0); }
static U marks(void) { return GetFileAttributesW(FILE_W) & 7; }
static int size(U n) {
    const H h = CreateFileW(FILE_W, 0x80000000, 3, 0, EXISTING, NORMAL, 0);
    const U is = GetFileSize(h, 0);
    return CloseHandle(h) && is == n;
}
static void clean(void) { CHECK(SetFileAttributesW(FILE_W, NORMAL) && DeleteFileW(FILE_W)); }
void mainCRTStartup(void) {
    SetFileAttributesW(FILE_W, NORMAL), DeleteFileW(FILE_W);
    U n;
    H h = make(NEW, READ_ONLY);
    CHECK(h != NONE && marks() == READ_ONLY && WriteFile(h, "abc", 3, &n, 0) && n == 3 && CloseHandle(h) && size(3));
    // Read-only: nobody writes, and nothing gets lost.
    CHECK(make(ALWAYS, NORMAL) == NONE && GetLastError() == 5 && make(ALWAYS, READ_ONLY) == NONE && GetLastError() == 5);
    CHECK(make(EXISTING, NORMAL) == NONE && GetLastError() == 5 && size(3) && marks() == READ_ONLY);
    clean();
    // Security attributes of zeros, as .NET 8 passes them.
    static uintptr_t nothing[3];
    CHECK((h = CreateFileW(FILE_W, 0x40000000, 3, nothing, NEW, NORMAL, 0)) != NONE && CloseHandle(h));
    clean();
    // An existing file keeps what it has.
    h = make(NEW, NORMAL);
    CHECK(h != NONE && !marks() && WriteFile(h, "abc", 3, &n, 0) && CloseHandle(h));
    CHECK((h = make(EXISTING, READ_ONLY | HIDDEN)) != NONE && CloseHandle(h) && !marks());
    CHECK((h = make(OPEN_OR_NEW, READ_ONLY | HIDDEN)) != NONE && GetLastError() == 183 && CloseHandle(h) && !marks() && size(3));
    clean();
    // A new read-only file cannot go with its handle, and none stays behind.
    const U gone = 0x04000000;
    CHECK(make(NEW, READ_ONLY | gone) == NONE && GetLastError() == 5 && GetFileAttributesW(FILE_W) == UINT32_MAX);
    CHECK(make(ALWAYS, READ_ONLY | gone) == NONE && GetLastError() == 5 && make(OPEN_OR_NEW, READ_ONLY | gone) == NONE);
    CHECK(GetFileAttributesW(FILE_W) == UINT32_MAX);
    CHECK((h = make(NEW, HIDDEN | gone)) != NONE && marks() == HIDDEN && CloseHandle(h) && GetFileAttributesW(FILE_W) == UINT32_MAX);
    // Hidden and system.
    CHECK((h = CreateFileA("C:\\wxe-marks.txt", 0x40000000, 3, 0, OPEN_OR_NEW, HIDDEN | SYSTEM, 0)) != NONE && !GetLastError());
    CHECK(WriteFile(h, "abc", 3, &n, 0) && CloseHandle(h) && marks() == (HIDDEN | SYSTEM));
    CHECK(make(ALWAYS, NORMAL) == NONE && GetLastError() == 5 && make(ALWAYS, HIDDEN) == NONE && GetLastError() == 5 && size(3));
    CHECK((h = make(EXISTING, NORMAL)) != NONE && CloseHandle(h) && size(3)); // opening is allowed
    CHECK((h = make(ALWAYS, HIDDEN | SYSTEM)) != NONE && GetLastError() == 183 && CloseHandle(h) && size(0) && marks() == (HIDDEN | SYSTEM));
    clean();
    ExitProcess(0);
}
