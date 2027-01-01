// SPDX-License-Identifier: MIT
// Calls that the compute part of a graphics driver needs. Exit 0, or the failing line.
typedef unsigned int u32;
typedef unsigned short u16;
typedef unsigned char u8;
typedef __UINTPTR_TYPE__ H;
#define API(type) __declspec(dllimport) type
API(void) ExitProcess(u32);
API(u32) GetLastError(void);
API(void) SetLastError(u32);
API(int) CloseHandle(H);
API(int) GetNumaProcessorNode(u8, u8 *);
API(H) CreateFileMappingNumaA(H, void *, u32, u32, u32, const char *, u32);
API(H) OpenFileMappingA(u32, int, const char *);
API(H) CreateFileA(const char *, u32, u32, void *, u32, u32, H);
API(int) WriteFile(H, const void *, u32, u32 *, void *);
API(int) ReadFile(H, void *, u32, u32 *, void *);
API(int) DeleteFileA(const char *);
API(int) ReplaceFileA(const char *, const char *, const char *, u32, void *, void *);
API(int) LookupAccountNameA(const char *, const char *, void *, u32 *, char *, u32 *, u32 *);
typedef struct { u16 length, capacity; u16 *buffer; } String;
API(u32) RtlConvertSidToUnicodeString(String *, const void *, u8);
API(void) RtlFreeUnicodeString(String *);

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int same(const char *a, const char *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static void put(const char *name, char c) {
    u32 n;
    H h = CreateFileA(name, 0x40000000, 0, 0, 2, 0x80, 0);
    CHECK(h != (H)-1 && WriteFile(h, &c, 1, &n, 0) && CloseHandle(h));
}

void start(void) {
    u8 node = 9;
    CHECK(GetNumaProcessorNode(0, &node) && node == 0);
    CHECK(!GetNumaProcessorNode(255, &node) && node == 255 && GetLastError() == 87);

    H map = CreateFileMappingNumaA((H)-1, 0, 4, 0, 4096, "wxe-compute-map", (u32)-1);
    CHECK(map);
    H again = OpenFileMappingA(4, 0, "wxe-compute-map");
    CHECK(again && CloseHandle(again) && CloseHandle(map));
    CHECK(!CreateFileMappingNumaA((H)-1, 0, 4, 0, 4096, 0, 7) && GetLastError() == 87);

    static const char to[] = "C:\\Windows\\Temp\\wxe-compute-to.txt", from[] = "C:\\Windows\\Temp\\wxe-compute-from.txt";
    char got = 0;
    u32 n;
    put(to, 'a'), put(from, 'b');
    CHECK(ReplaceFileA(to, from, 0, 0, 0, 0));
    H h = CreateFileA(to, 0x80000000, 0, 0, 3, 0, 0);
    CHECK(h != (H)-1 && ReadFile(h, &got, 1, &n, 0) && n == 1 && got == 'b' && CloseHandle(h));
    CHECK(DeleteFileA(to) && !DeleteFileA(from));
    CHECK(!ReplaceFileA(0, from, 0, 0, 0, 0) && GetLastError() == 87);

    static u32 sid[17];
    static char domain[64];
    u32 size = 0, letters = 0, use = 0;
    CHECK(!LookupAccountNameA(0, "Administrators", 0, &size, 0, &letters, &use) && GetLastError() == 122);
    CHECK(size == 16 && letters == 8);
    CHECK(LookupAccountNameA(0, "Administrators", sid, &size, domain, &letters, &use));
    CHECK(letters == 7 && same(domain, "BUILTIN") && use == 4);
    CHECK(!LookupAccountNameA(0, "nobody of this name", sid, &size, domain, &letters, &use) && GetLastError() == 1332);

    static const char text[] = "S-1-5-32-544";
    String s = {0};
    CHECK(!RtlConvertSidToUnicodeString(&s, sid, 1) && s.length == 24 && s.capacity == 26);
    for (u32 i = 0; i < 13; ++i) CHECK(s.buffer[i] == (u16)text[i]);
    RtlFreeUnicodeString(&s);
    // A single spare byte cannot hold a UTF-16 terminator.
    u16 edge[13];
    for (u16 bytes = 24; bytes <= 26; ++bytes) {
        edge[12] = 0x7b7b;
        String fixed = {0, bytes, edge};
        CHECK(!RtlConvertSidToUnicodeString(&fixed, sid, 0));
        CHECK(fixed.length == 24 && fixed.capacity == bytes && fixed.buffer == edge);
        for (u32 i = 0; i < 12; ++i) CHECK(edge[i] == (u16)text[i]);
        CHECK(edge[12] == (bytes == 26 ? 0 : 0x7b7b));
    }
    u16 room[4];
    String small = {0, sizeof room, room};
    CHECK(RtlConvertSidToUnicodeString(&small, sid, 0) == 0x80000005);
    sid[0] = 0;
    CHECK(RtlConvertSidToUnicodeString(&s, sid, 1) == 0xc0000078);
    ExitProcess(0);
}
