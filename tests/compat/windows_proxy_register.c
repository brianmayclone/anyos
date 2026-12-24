// SPDX-License-Identifier: MIT
// Registration of a proxy DLL with the tables that MIDL generates, and the
// profile type of the user. Exit 0, or the line that failed.
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef __UINTPTR_TYPE__ H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(u32);
API(u32) GetModuleFileNameW(H, u16 *, u32);
API(int) GetProfileType(u32 *);
API(long) RegOpenKeyExW(H, const u16 *, u32, u32, H *);
API(long) RegQueryValueExW(H, const u16 *, u32 *, u32 *, void *, u32 *);
API(long) RegCloseKey(H);
API(u32) NdrDllRegisterProxy(H, const void *, const void *);
API(u32) NdrDllUnregisterProxy(H, const void *, const void *);

typedef struct { const u8 *iid; const void *server; u32 methods; const void *dispatch; } Stub;
typedef struct {
    const void *const *proxies;
    const Stub *const *stubs;
    const char *const *names;
    const void *const *delegated;
    const void *find;
    u16 count, version;
    const void *async;
    H reserved[3];
} File;
// {7C1E57A0-0001-4B2D-9A3F-0102030405xx}
#define ID(x) {0xa0, 0x57, 0x1e, 0x7c, 1, 0, 0x2d, 0x4b, 0x9a, 0x3f, 1, 2, 3, 4, 5, x}
static const u8 first[16] = ID(6), second[16] = ID(7), factory[16] = ID(8);
static const Stub a = {first, 0, 5, 0}, b = {second, 0, 12, 0};
static const Stub *const stubs[] = {&a, &b, 0};
static const char *const names[] = {"IWxeFirst", "IWxeSecond", 0};
static const File file = {.stubs = stubs, .names = names, .count = 2, .version = 2};
static const File *const files[] = {&file, 0};

#define FIRST L"{7C1E57A0-0001-4B2D-9A3F-010203040506}"
#define SECOND L"{7C1E57A0-0001-4B2D-9A3F-010203040507}"
#define FACTORY L"{7C1E57A0-0001-4B2D-9A3F-010203040508}"
static const H classes = (H)(__INTPTR_TYPE__)(int)0x80000000u;
static int same(const u16 *x, const u16 *y) {
    while (*x && *x == *y) ++x, ++y;
    return *x == *y;
}
static int holds(const u16 *path, const u16 *name, const u16 *want) {
    u16 text[300];
    u32 bytes = sizeof text, type = 0;
    H key;
    if (RegOpenKeyExW(classes, path, 0, 1, &key)) return 0;
    long err = RegQueryValueExW(key, name, 0, &type, text, &bytes);
    RegCloseKey(key);
    return !err && type == 1 && same(text, want);
}
static int missing(const u16 *path) {
    H key;
    return RegOpenKeyExW(classes, path, 0, 1, &key) == 2;
}
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
void __stdcall start(void) {
    static u16 image[300];
    u32 flags = 9;
    CHECK(GetModuleFileNameW(0, image, 300));
    CHECK(NdrDllRegisterProxy(0, 0, factory) == 0x80070057u);
    CHECK(!NdrDllRegisterProxy(0, files, factory));
    CHECK(holds(L"CLSID\\" FACTORY, 0, L"PSFactoryBuffer"));
    CHECK(holds(L"CLSID\\" FACTORY L"\\InProcServer32", 0, image));
    CHECK(holds(L"CLSID\\" FACTORY L"\\InProcServer32", L"ThreadingModel", L"Both"));
    CHECK(holds(L"Interface\\" FIRST, 0, L"IWxeFirst") && holds(L"Interface\\" SECOND, 0, L"IWxeSecond"));
    CHECK(holds(L"Interface\\" SECOND L"\\ProxyStubClsid32", 0, FACTORY));
    CHECK(holds(L"Interface\\" FIRST L"\\NumMethods", 0, L"5") && holds(L"Interface\\" SECOND L"\\NumMethods", 0, L"12"));
    CHECK(!NdrDllUnregisterProxy(0, files, factory));
    CHECK(missing(L"CLSID\\" FACTORY) && missing(L"Interface\\" FIRST) && missing(L"Interface\\" SECOND));
    CHECK(!NdrDllUnregisterProxy(0, files, factory)); // nothing left is no error

    // Without a class the factory goes by the first interface.
    CHECK(!NdrDllRegisterProxy(0, files, 0) && holds(L"Interface\\" SECOND L"\\ProxyStubClsid32", 0, FIRST));
    CHECK(!NdrDllUnregisterProxy(0, files, 0) && missing(L"CLSID\\" FIRST));

    CHECK(GetProfileType(&flags) && !flags);
    CHECK(!GetProfileType(0));
    ExitProcess(0);
}
