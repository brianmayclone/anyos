// SPDX-License-Identifier: MIT
// The types, names and languages of the resources in a program, and fault
// reports that nobody sends. Exit 0, or the line.
typedef unsigned int u32;
typedef unsigned short u16;
typedef __UINTPTR_TYPE__ H;
typedef __INTPTR_TYPE__ L;
#define STD __stdcall
#define API(type) __declspec(dllimport) type STD
API(void) ExitProcess(u32);
API(u32) GetLastError(void);
API(int) EnumResourceTypesW(H, void *, L);
API(int) EnumResourceTypesA(H, void *, L);
API(int) EnumResourceNamesW(H, const u16 *, void *, L);
API(int) EnumResourceNamesA(H, const char *, void *, L);
API(int) EnumResourceNamesExW(H, const u16 *, void *, L, u32, u16);
API(int) EnumResourceLanguagesW(H, const u16 *, const u16 *, void *, L);
API(H) LoadLibraryExW(const u16 *, H, u32);
API(int) FreeLibrary(H);
API(u32) GetModuleFileNameW(H, u16 *, u32);
API(H) FindResourceW(H, const u16 *, const u16 *);
API(u32) SizeofResource(H, H);
API(const u16 *) LoadResource(H, H);
API(u32) WerReportCreate(const u16 *, u32, void *, H *);
API(u32) WerReportSetParameter(H, u32, const u16 *, const u16 *);
API(u32) WerReportSubmit(H, u32, u32, u32 *);
API(u32) WerReportCloseHandle(H);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static u32 calls, seen;
static H module;

static int same(const u16 *a, const char *b) {
    while (*b && *a == (u16)*b) ++a, ++b;
    return !*b && !*a;
}
static int same_a(const char *a, const char *b) {
    while (*b && *a == *b) ++a, ++b;
    return !*b && !*a;
}
static int STD type_w(H m, const u16 *type, L data) {
    CHECK(m == module && data == 5);
    ++calls;
    seen |= (H)type > 65535 ? (same(type, "PACK") ? 1 : 8) : (H)type == 10 ? 2 : 8;
    return 1;
}
static int STD type_a(H m, const char *type, L data) {
    CHECK(m == module && data == 5);
    ++calls;
    seen |= (H)type > 65535 ? (same_a(type, "PACK") ? 1 : 8) : (H)type == 10 ? 2 : 8;
    return 1;
}
static int STD name_w(H m, const u16 *type, const u16 *name, L data) {
    CHECK(m == module && data == 6 && same(type, "Pack"));
    ++calls;
    seen |= (H)name > 65535 ? (same(name, "FIRST.7Z") ? 1 : same(name, "SECOND") ? 2 : 8) : (H)name == 42 ? 4 : 8;
    return 1;
}
static int STD name_a(H m, const char *type, const char *name, L data) {
    CHECK(m == module && data == 6 && same_a(type, "PACK"));
    ++calls;
    seen |= (H)name > 65535 ? (same_a(name, "FIRST.7Z") ? 1 : same_a(name, "SECOND") ? 2 : 8) : (H)name == 42 ? 4 : 8;
    return 1;
}
static int STD stop(H m, const u16 *type, const u16 *name, L data) {
    (void)m, (void)type, (void)name, (void)data;
    ++calls;
    return 0;
}
static int STD language(H m, const u16 *type, const u16 *name, u16 id, L data) {
    CHECK(m == module && data == 7 && same(type, "PACK") && (H)name == 42);
    ++calls;
    seen |= id == 0x407 ? 1 : id == 0x409 ? 2 : 8;
    return 1;
}
#define RUN(call, n, bits) do { calls = seen = 0; CHECK(call); CHECK(calls == (n) && seen == (bits)); } while (0)
void STD start(void) {
    RUN(EnumResourceTypesW(0, type_w, 5), 2, 3);
    RUN(EnumResourceTypesA(0, type_a, 5), 2, 3);
    RUN(EnumResourceNamesW(0, L"Pack", name_w, 6), 3, 7);
    RUN(EnumResourceNamesExW(0, L"Pack", name_w, 6, 1, 0), 3, 7);
    RUN(EnumResourceNamesA(0, "PACK", name_a, 6), 3, 7);
    RUN(EnumResourceLanguagesW(0, L"PACK", (const u16 *)42, language, 7), 2, 3);
    calls = 0;
    CHECK(!EnumResourceNamesW(0, L"PACK", stop, 0) && GetLastError() == 15106 && calls == 1);
    CHECK(!EnumResourceNamesW(0, L"NONE", stop, 0) && GetLastError() == 1813 && calls == 1);
    CHECK(!EnumResourceNamesW(0, L"PACK", 0, 0) && GetLastError() == 87);

    // The same out of the file, flat and as an image. No code of it runs.
    static u16 path[300];
    CHECK(GetModuleFileNameW(0, path, 300));
    for (u32 i = 0; i < 2; ++i) {
        module = LoadLibraryExW(path, 0, i ? 0x22 : 2);
        CHECK(module && (module & 3) == (i ? 2 : 1) && *(const u16 *)(module & ~(H)3) == 0x5a4d);
        RUN(EnumResourceTypesW(module, type_w, 5), 2, 3);
        RUN(EnumResourceNamesW(module, L"Pack", name_w, 6), 3, 7);
        RUN(EnumResourceLanguagesW(module, L"PACK", (const u16 *)42, language, 7), 2, 3);
        H found = FindResourceW(module, L"SECOND", L"PACK");
        CHECK(found && SizeofResource(module, found) == 2 && *LoadResource(module, found) == 2);
        CHECK(FreeLibrary(module) && !FreeLibrary(module) && !FindResourceW(module, L"SECOND", L"PACK"));
    }
    CHECK(!LoadLibraryExW(L"C:\\missing-data.dll", 0, 2) && GetLastError() == 2);

    H report = 1, second;
    u32 result = 0;
    CHECK(WerReportCreate(0, 0, 0, &report) == 0x80070057u && !report);
    CHECK(!WerReportCreate(L"Test", 1, 0, &report) && report && !WerReportCreate(L"Test", 1, 0, &second) && second != report);
    CHECK(!WerReportSetParameter(report, 0, L"a", L"b") && WerReportSetParameter(report, 10, L"a", L"b") == 0x80070057u);
    CHECK(!WerReportSubmit(report, 1, 0, &result) && result == 5); // WerDisabled
    CHECK(!WerReportCloseHandle(report) && WerReportCloseHandle(report) == 0x80070006u && !WerReportCloseHandle(second));
    ExitProcess(0);
}
