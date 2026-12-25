// SPDX-License-Identifier: MIT
// A file that is deleted or replaced while open: its handles keep the content
// and can still write, and a new file of the name has nothing to do with it.
// The exit code names the failed check.
typedef unsigned U;
typedef unsigned short W;
typedef void *H;
#define API __declspec(dllimport)
API H CreateFileW(const W *, U, U, void *, U, U, H);
API int ReadFile(H, void *, U, U *, void *);
API int WriteFile(H, const void *, U, U *, void *);
API int SetFilePointerEx(H, long long, long long *, U);
API int GetFileSizeEx(H, long long *);
API int SetEndOfFile(H);
API int FlushFileBuffers(H);
API int CloseHandle(H);
API int DeleteFileW(const W *);
API int MoveFileExW(const W *, const W *, U);
API int SetFileInformationByHandle(H, U, void *, U);
API U GetFileAttributesW(const W *);
API U GetLastError(void);
API _Noreturn void ExitProcess(U);
#define BAD ((H)-1)
#define CHECK(n, what) do { if (!(what)) ExitProcess(n); } while (0)
enum { READ = 0x80000000u, WRITE = 0x40000000, DELETE = 0x10000, ALL = 7, ALWAYS = 2, EXISTING = 3, SIZE = 20000 };
static const W name[] = L"C:\\Users\\Public\\Offen.tmp", other_case[] = L"C:\\Users\\Public\\OFFEN.TMP",
               fresh[] = L"C:\\Users\\Public\\neu.tmp";
static unsigned char data[SIZE], back[SIZE];

static int put(H file, long long at, unsigned char what, U n) {
    U done;
    for (U i = 0; i < n; ++i) data[i] = what;
    return SetFilePointerEx(file, at, 0, 0) && WriteFile(file, data, n, &done, 0) && done == n;
}
static int all(H file, long long at, unsigned char what, U n) {
    U done;
    if (!SetFilePointerEx(file, at, 0, 0) || !ReadFile(file, back, n, &done, 0) || done != n) return 0;
    for (U i = 0; i < n; ++i) if (back[i] != what) return 0;
    return 1;
}
static H make(const W *path, unsigned char what) {
    H file = CreateFileW(path, READ | WRITE | DELETE, ALL, 0, ALWAYS, 0, 0);
    return file != BAD && put(file, 0, what, SIZE) ? file : BAD;
}
// The handles of a file without a name, beside a new file of the name.
static void lives(U n, H file, H second, unsigned char what, unsigned char in_new) {
    long long size;
    H next = in_new ? CreateFileW(name, READ | WRITE | DELETE, ALL, 0, EXISTING, 0, 0) : make(name, in_new = 9);
    CHECK(n, next != BAD);
    CHECK(n + 1, all(file, 0, what, SIZE) && all(second, 0, what, SIZE));
    CHECK(n + 2, put(file, 100, 5, 4096) && put(file, SIZE, 6, 3000)); // inside and behind the end
    CHECK(n + 3, FlushFileBuffers(file) && GetFileSizeEx(second, &size) && size == SIZE + 3000);
    CHECK(n + 4, all(second, 0, what, 100) && all(second, 100, 5, 4096) && all(second, SIZE, 6, 3000));
    CHECK(n + 5, SetFilePointerEx(file, 50, 0, 0) && SetEndOfFile(file) && GetFileSizeEx(second, &size) && size == 50);
    CHECK(n + 6, CloseHandle(file) && CloseHandle(second) && all(next, 0, in_new, SIZE));
    CHECK(n + 7, GetFileSizeEx(next, &size) && size == SIZE && CloseHandle(next) && GetFileAttributesW(name) != ~0u);
    CHECK(n + 8, DeleteFileW(name) && GetFileAttributesW(name) == ~0u && GetLastError() == 2);
}

void mainCRTStartup(void) {
    H file = make(name, 1), second = CreateFileW(name, READ, ALL, 0, EXISTING, 0, 0);
    CHECK(1, file != BAD && second != BAD);
    CHECK(2, DeleteFileW(other_case) && GetFileAttributesW(name) == ~0u);
    lives(10, file, second, 1, 0);

    file = make(name, 2), second = CreateFileW(other_case, READ, ALL, 0, EXISTING, 0, 0);
    U now = 3; // FILE_DISPOSITION_DELETE | POSIX_SEMANTICS
    CHECK(3, file != BAD && second != BAD && SetFileInformationByHandle(file, 21, &now, 4));
    CHECK(4, GetFileAttributesW(name) == ~0u);
    lives(20, file, second, 2, 0);

    file = make(name, 3), second = CreateFileW(name, READ, ALL, 0, EXISTING, 0, 0);
    H source = make(fresh, 8);
    CHECK(5, file != BAD && second != BAD && source != BAD && CloseHandle(source));
    CHECK(6, MoveFileExW(fresh, name, 1) && GetFileAttributesW(fresh) == ~0u);
    lives(30, file, second, 3, 8);

    // A handle that does not share deletion keeps the name.
    file = CreateFileW(name, READ | WRITE, 3, 0, ALWAYS, 0, 0);
    CHECK(40, file != BAD && !DeleteFileW(name) && GetLastError() == 32);
    CHECK(41, !DeleteFileW(other_case) && GetLastError() == 32 && GetFileAttributesW(name) != ~0u);
    CHECK(42, CloseHandle(file) && DeleteFileW(name) && GetFileAttributesW(name) == ~0u);

    // The file goes with its handle, another handle still reads it.
    file = CreateFileW(name, READ | WRITE | DELETE, ALL, 0, ALWAYS, 0x04000000, 0);
    second = CreateFileW(other_case, READ, ALL, 0, EXISTING, 0, 0);
    CHECK(43, file != BAD && second != BAD && put(file, 0, 4, SIZE) && CloseHandle(file));
    CHECK(44, all(second, 0, 4, SIZE) && CloseHandle(second) && GetFileAttributesW(name) == ~0u);

    // A large file stays on the disk until the last handle is closed.
    file = make(name, 1), second = CreateFileW(name, READ, ALL, 0, EXISTING, 0, 0);
    for (int i = 1; i < 2000; ++i) CHECK(45, put(file, (long long)i * SIZE, (unsigned char)i, SIZE));
    CHECK(46, second != BAD && DeleteFileW(name) && GetFileAttributesW(name) == ~0u);
    source = make(name, 9);
    CHECK(47, source != BAD && put(file, 700ll * SIZE, 77, SIZE) && put(file, 2000ll * SIZE, 78, SIZE));
    for (int i = 1; i < 2000; i += 37) CHECK(48, all(second, (long long)i * SIZE, (unsigned char)(i == 700 ? 77 : i), SIZE));
    CHECK(49, all(second, 700ll * SIZE, 77, SIZE) && all(second, 2000ll * SIZE, 78, SIZE) && CloseHandle(file) && CloseHandle(second));
    CHECK(50, all(source, 0, 9, SIZE) && CloseHandle(source) && DeleteFileW(name));
    ExitProcess(0);
}
