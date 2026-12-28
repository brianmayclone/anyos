// SPDX-License-Identifier: MIT
// CreateFile2 with everything that CreateFileW takes. std::filesystem::remove
// of the C++ library opens a file like this. The exit code names the failed check.
typedef unsigned U;
typedef unsigned short W;
typedef void *H;
#define API __declspec(dllimport)
#define CALL __stdcall
API H CALL CreateFile2(const W *, U, U, U, const void *);
API int CALL CloseHandle(H);
API int CALL WriteFile(H, const void *, U, U *, void *);
API int CALL SetFileInformationByHandle(H, U, void *, U);
API unsigned char CALL CreateSymbolicLinkW(const W *, const W *, U);
API int CALL SetFileAttributesW(const W *, U);
API U CALL GetFileAttributesW(const W *);
API int CALL GetHandleInformation(H, U *);
API int CALL DeleteFileW(const W *);
API U CALL GetLastError(void);
API _Noreturn void CALL ExitProcess(U);
#define BAD ((H)-1)
#define NONE (~0u)
#define CHECK(n, what) do { if (!(what)) ExitProcess(n); } while (0)
enum { WRITE = 0x40000000, DELETE = 0x10000, ATTRIBUTES = 0x180, ALL = 7, NEW = 1, EXISTING = 3,
       BACKUP = 0x02000000, REPARSE = 0x00200000, ON_CLOSE = 0x04000000 };
typedef struct { U size, attributes, flags, qos; void *security; H source; } Extended;
typedef struct { U size; void *descriptor; int inherit; } Security;
static const W file[] = L"C:\\Users\\Public\\cf2.tmp", link[] = L"C:\\Users\\Public\\cf2-link.tmp",
               folder[] = L"C:\\Users\\Public";

static H open(const W *path, U access, U how, U attributes, U flags, void *security) {
    Extended e = {sizeof e, attributes, flags, 0, security, 0};
    return CreateFile2(path, access, ALL, how, &e);
}
static int make(U attributes) {
    U done;
    H h = open(file, WRITE, NEW, attributes, 0, 0);
    return h != BAD && WriteFile(h, "x", 1, &done, 0) && CloseHandle(h);
}
// As the C++ library does it: the entry itself, read-only or not, at once.
static int removed(const W *path) {
    U how = 0x13; // DELETE, POSIX_SEMANTICS, IGNORE_READONLY_ATTRIBUTE
    H h = open(path, DELETE | ATTRIBUTES, EXISTING, 0, BACKUP | REPARSE, 0);
    return h != BAD && SetFileInformationByHandle(h, 21, &how, 4) && CloseHandle(h);
}

void mainCRTStartup(void) {
    SetFileAttributesW(file, 0x80);
    DeleteFileW(file);
    DeleteFileW(link);

    CHECK(1, make(0x80) && removed(file));
    CHECK(2, GetFileAttributesW(file) == NONE && GetLastError() == 2);
    CHECK(3, make(1) && (GetFileAttributesW(file) & 1) && removed(file) && GetFileAttributesW(file) == NONE);

    // The link goes, not the file behind it.
    CHECK(10, make(2) && (GetFileAttributesW(file) & 2));
    CHECK(11, CreateSymbolicLinkW(link, file, 0) && removed(link));
    CHECK(12, GetFileAttributesW(link) == NONE && GetFileAttributesW(file) != NONE);

    H h = open(file, DELETE, EXISTING, 0, ON_CLOSE, 0);
    CHECK(20, h != BAD && CloseHandle(h) && GetFileAttributesW(file) == NONE);

    Security s = {sizeof s, 0, 1};
    U about = 0;
    h = open(folder, ATTRIBUTES, EXISTING, 0, BACKUP, &s);
    CHECK(30, h != BAD && GetHandleInformation(h, &about) && (about & 1) && CloseHandle(h));
    h = CreateFile2(file, WRITE, ALL, NEW, 0);
    CHECK(31, h != BAD && GetHandleInformation(h, &about) && CloseHandle(h) && DeleteFileW(file));

    Extended wrong = {sizeof wrong - 4, 0, 0, 0, 0, 0};
    CHECK(40, CreateFile2(folder, 0, ALL, EXISTING, &wrong) == BAD && GetLastError() == 87);
    CHECK(41, open(folder, 0, EXISTING, BACKUP, 0, 0) == BAD && GetLastError() == 87);
    ExitProcess(0);
}
