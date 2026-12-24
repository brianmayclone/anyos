// SPDX-License-Identifier: MIT
// The WinINet cache as a program fills, reads, changes and empties it.
typedef __UINTPTR_TYPE__ P;
typedef unsigned u32;
typedef unsigned short u16;
typedef unsigned long long u64;
#define NULL ((void *)0)
#define I __declspec(dllimport)
#define API __stdcall
typedef struct {
    u32 bytes;
    u16 *url, *local;
    u32 type, uses, hits, size[2], modified[2], expires[2], accessed[2], synced[2];
    u16 *header;
    u32 header_units;
    u16 *extension;
    u32 exempt;
} Info;
I void API ExitProcess(u32);
I u32 API GetLastError(void);
I P API CreateFileW(const u16 *, u32, u32, void *, u32, u32, P);
I int API WriteFile(P, const void *, u32, u32 *, void *);
I int API CloseHandle(P);
I u32 API GetFileAttributesW(const u16 *);
I int API GetUrlCacheEntryInfoW(const u16 *, Info *, u32 *);
I int API CreateUrlCacheEntryW(const u16 *, u32, const u16 *, u16 *, u32);
I int API CommitUrlCacheEntryW(const u16 *, const u16 *, u64, u64, u32, const u16 *, u32, const u16 *, const u16 *);
I int API SetUrlCacheEntryInfoW(const u16 *, const Info *, u32);
I int API DeleteUrlCacheEntryW(const u16 *);
I int API RetrieveUrlCacheEntryFileW(const u16 *, Info *, u32 *, u32);
I int API UnlockUrlCacheEntryFileW(const u16 *, u32);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int same(const u16 *a, const u16 *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static void put(const u16 *path, const char *text, u32 n) {
    u32 done;
    P h = CreateFileW(path, 0x40000000, 0, NULL, 2, 0, 0);
    CHECK(h != (P)-1 && WriteFile(h, text, n, &done, NULL) && done == n && CloseHandle(h));
}
void mainCRTStartup(void) {
    static const u16 url[] = L"https://test.invalid/a%20b/data.json?x=1", head[] = L"HTTP/1.1 404 Not Found\r\n\r\n";
    static u16 path[260], second[260], missing[] = L"https://test.invalid/none";
    static union { Info info; char room[2048]; } b;
    u32 n = sizeof b;
    DeleteUrlCacheEntryW(url); // left by an earlier run
    CHECK(!GetUrlCacheEntryInfoW(url, &b.info, &n) && GetLastError() == 2);
    CHECK(!DeleteUrlCacheEntryW(url) && GetLastError() == 2);
    CHECK(!UnlockUrlCacheEntryFileW(url, 0) && GetLastError() == 2);
    CHECK(CreateUrlCacheEntryW(url, 0, L"json", path, 0) && GetFileAttributesW(path) != ~0u);
    CHECK(CreateUrlCacheEntryW(url, 0, L"json", second, 0) && !same(path, second));
    CHECK(!GetUrlCacheEntryInfoW(url, &b.info, &n)); // not committed yet
    put(path, "12345", 5);
    CHECK(CommitUrlCacheEntryW(url, path, 0x1122334455667788, 0x99, 1, head, 26, L"json", NULL));
    n = 10;
    CHECK(!GetUrlCacheEntryInfoW(url, NULL, &n) && GetLastError() == 122 && n > sizeof(Info) && n < sizeof b);
    u32 need = n;
    CHECK(GetUrlCacheEntryInfoW(url, &b.info, &n) && n == need && b.info.bytes == sizeof(Info));
    CHECK(same(b.info.url, url) && same(b.info.local, path) && same(b.info.header, head) && b.info.header_units == 26);
    CHECK(same(b.info.extension, L"json") && b.info.size[0] == 5 && !b.info.size[1] && (b.info.type & 1));
    CHECK(b.info.expires[0] == 0x55667788 && b.info.expires[1] == 0x11223344 && b.info.modified[0] == 0x99 && b.info.accessed[1]);
    // Another file replaces the first one, which goes away.
    put(second, "123", 3);
    CHECK(CommitUrlCacheEntryW(url, second, 0, 0, 1, NULL, 0, NULL, NULL) && GetFileAttributesW(path) == ~0u);
    n = sizeof b;
    CHECK(GetUrlCacheEntryInfoW(url, &b.info, &n) && b.info.size[0] == 3 && !b.info.header && !b.info.extension);
    Info change = {.bytes = sizeof change, .expires = {7, 8}, .header = (u16 *)head, .header_units = 10};
    CHECK(SetUrlCacheEntryInfoW(url, &change, 0x480) && !SetUrlCacheEntryInfoW(missing, &change, 0x80));
    n = sizeof b;
    CHECK(GetUrlCacheEntryInfoW(url, &b.info, &n) && b.info.expires[0] == 7 && b.info.header_units == 10 && b.info.size[0] == 3);
    // A file in use is deleted once it is released.
    n = sizeof b;
    CHECK(RetrieveUrlCacheEntryFileW(url, &b.info, &n, 0) && same(b.info.local, second));
    CHECK(!DeleteUrlCacheEntryW(url) && GetLastError() == 5 && GetFileAttributesW(second) != ~0u);
    CHECK(UnlockUrlCacheEntryFileW(url, 0) && GetFileAttributesW(second) == ~0u);
    n = sizeof b;
    CHECK(!RetrieveUrlCacheEntryFileW(url, &b.info, &n, 0) && GetLastError() == 2);
    // An entry may have a header only.
    CHECK(CommitUrlCacheEntryW(url, NULL, 0, 0, 1, head, 26, NULL, NULL));
    n = sizeof b;
    CHECK(GetUrlCacheEntryInfoW(url, &b.info, &n) && !b.info.local && same(b.info.header, head) && DeleteUrlCacheEntryW(url));
    ExitProcess(0);
}
