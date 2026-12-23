// SPDX-License-Identifier: MIT
// Replacing, deleting and identifying files while handles are open.
typedef unsigned u32;
typedef unsigned long long P;
typedef unsigned short W;
#define I __declspec(dllimport)
I __declspec(noreturn) void ExitProcess(u32);
I u32 GetLastError(void);
I u32 GetTempPathW(u32, W *);
I int CloseHandle(P);
I P CreateFileW(const W *, u32, u32, void *, u32, u32, P);
I int ReadFile(P, void *, u32, u32 *, void *);
I int WriteFile(P, const void *, u32, u32 *, void *);
I int MoveFileExW(const W *, const W *, u32);
I int DeleteFileW(const W *);
I int GetFileInformationByHandle(P, void *);
I u32 GetFileAttributesW(const W *);
I u32 SetFilePointer(P, int, void *, u32);
enum { READ = 0x80000000u, WRITE = 0x40000000, SHARE = 7, REPLACE = 1, NONE = -1 };
typedef struct { u32 attributes, times[6], volume, high, low, links, id_high, id_low; } Info;
static u32 step;
#define CHECK(x) do { ++step; if (!(x)) ExitProcess(step); } while (0)
static W a[300], b[300];
static void name(W *out, const W *leaf) {
    u32 n = GetTempPathW(260, out);
    while ((out[n++] = *leaf++)) {}
}
static P make(const W *path, char text) {
    u32 n = 0;
    P h = CreateFileW(path, READ | WRITE, SHARE, 0, 2, 0, 0);
    CHECK(h != (P)NONE && WriteFile(h, &text, 1, &n, 0) && n == 1);
    // exFAT identifies a file by its first cluster, which the first handle
    // of a new file does not know yet.
    CHECK(CloseHandle(h) && (h = CreateFileW(path, READ | WRITE, SHARE, 0, 3, 0, 0)) != (P)NONE);
    return h;
}
static char first(P h) {
    char c = 0;
    u32 n = 0;
    CHECK(SetFilePointer(h, 0, 0, 0) == 0 && ReadFile(h, &c, 1, &n, 0) && n == 1);
    return c;
}
static Info info(P h) {
    static Info i;
    CHECK(GetFileInformationByHandle(h, &i));
    return i;
}
void mainCRTStartup(void) {
    name(a, L"wxe-identity-a.tmp"), name(b, L"wxe-identity-b.tmp");
    DeleteFileW(a), DeleteFileW(b);
    P first_file = make(a, 'a'), second = make(b, 'b');
    Info x = info(first_file), y = info(second);
    CHECK(x.links == 1 && y.links == 1 && x.volume == y.volume);
    CHECK((x.id_low | x.id_high) && (x.id_low != y.id_low || x.id_high != y.id_high));
    CHECK(CloseHandle(first_file) && CloseHandle(second));
    // A replaced name keeps the identity of the moved file.
    CHECK(!MoveFileExW(a, b, 0) && GetLastError() == 183);
    CHECK(MoveFileExW(a, b, REPLACE) && GetFileAttributesW(a) == (u32)NONE);
    P moved = CreateFileW(b, READ, SHARE, 0, 3, 0, 0);
    CHECK(moved != (P)NONE && first(moved) == 'a');
    y = info(moved);
    CHECK(x.id_low == y.id_low && x.id_high == y.id_high && y.links == 1);
    // The data stays until the last handle closes.
    CHECK(DeleteFileW(b) && first(moved) == 'a');
    CHECK(CloseHandle(moved) && GetFileAttributesW(b) == (u32)NONE);
    CHECK(CreateFileW(b, READ, SHARE, 0, 3, 0, 0) == (P)NONE && GetLastError() == 2);
    P again = make(b, 'c');
    CHECK(first(again) == 'c' && CloseHandle(again) && DeleteFileW(b));
    ExitProcess(0);
}
