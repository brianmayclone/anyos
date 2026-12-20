// SPDX-License-Identifier: MIT
// Synthetic desktop package query. Exit 42 denotes an ordinary unpackaged launch.
#include <stdint.h>
typedef uint16_t Unit;
typedef unsigned U32;
typedef struct {
    U32 reserved, architecture;
    uint64_t version;
    const Unit *name, *publisher, *resource, *publisher_id;
} Id;
__declspec(dllimport) int GetCurrentPackageId(U32 *, void *);
__declspec(dllimport) int GetCurrentPackageFamilyName(U32 *, Unit *);
__declspec(dllimport) int GetCurrentPackageFullName(U32 *, Unit *);
__declspec(dllimport) int GetCurrentApplicationUserModelId(U32 *, Unit *);
__declspec(dllimport) __declspec(noreturn) void ExitProcess(U32);
static int same(const Unit *x, const Unit *y) {
    if (!x || !y) return 0;
    while (*x && *x == *y) ++x, ++y;
    return *x == *y;
}
static int check(int (*api)(U32 *, Unit *), const Unit *expected) {
    Unit buffer[150];
    buffer[0] = 123;
    U32 size = 0, need = 1;
    while (expected[need - 1]) ++need;
    if (api(&size, 0) != 122 || size != need) return 0;
    --size;
    return api(&size, buffer) == 122 && size == need && buffer[0] == 123 &&
           !api(&size, buffer) && size == need && same(buffer, expected);
}
__declspec(dllimport) U32 GetFileAttributesW(const Unit *);
__declspec(dllimport) U32 RoInitialize(U32);
__declspec(dllimport) void RoUninitialize(void);
__declspec(dllimport) U32 RoGetActivationFactory(void *, const U32 *, void **);
__declspec(dllimport) U32 WindowsCreateString(const Unit *, U32, void **);
__declspec(dllimport) U32 WindowsDeleteString(void *);
__declspec(dllimport) const Unit *WindowsGetStringRawBuffer(void *, U32 *);
typedef U32 (*Property)(void *, void **);
typedef U32 (*Release)(void *);
typedef U32 (*Lookup)(void *, void *, void **);
typedef U32 (*HasKey)(void *, void *, uint8_t *);
typedef U32 (*Insert)(void *, void *, void *, uint8_t *);
typedef U32 (*Remove)(void *, void *);
#define METHOD(x,T,n) ((*(T **)x)[n])

static void *factory(const Unit *name, const U32 *iid) {
    U32 n = 0;
    while (name[n]) ++n;
    void *s, *out;
    if (WindowsCreateString(name, n, &s) || RoGetActivationFactory(s, iid, &out) ||
        WindowsDeleteString(s)) ExitProcess(10);
    return out;
}
static void settings(int active) {
    static const U32 app[] = {0x5612147b, 0x45e3e843, 0x1606d894, 0x178e3c9e};
    static const U32 property[] = {0x629bdbc8, 0x4ff4d932, 0x968db996, 0x58e8c1c5};
    static const U32 map[] = {0x1b0d3570, 0x5ec20877, 0x953b2c8a, 0xca6a5039};
    typedef U32 (*Query)(void *, const U32 *, void **);
    if (RoInitialize(1)) ExitProcess(11);
    void *f = factory(L"Windows.Storage.ApplicationData", app);
    void *current, *local, *set, *values;
    U32 hr = METHOD(f, Property, 6)(f, &current);
    METHOD(f, Release, 2)(f);
    if (!active) {
        if (hr != 0x80073d54 || current) ExitProcess(12);
        RoUninitialize();
        return;
    }
    if (hr || METHOD(current, Property, 10)(current, &local) ||
        METHOD(local, Property, 8)(local, &set) || METHOD(set, Query, 0)(set, map, &values))
        ExitProcess(13);
    static const U32 app2[] = {0x9e65cd69, 0x4e320ba3, 0x2db029be, 0x387660e6};
    static const U32 item[] = {0x4207a996, 0x42f7ca2f, 0x108be8bd, 0x307f7a45};
    static const U32 unknown[] = {0, 0, 0xc0, 0x46000000};
    void *second, *folder, *as_item, *owner, *path;
    if (METHOD(current, Query, 0)(current, app2, &second) ||
        METHOD(second, Query, 0)(second, unknown, &owner) || owner != current ||
        METHOD(second, Property, 6)(second, &folder) ||
        METHOD(folder, Query, 0)(folder, item, &as_item))
        ExitProcess(18);
    METHOD(owner, Release, 2)(owner);
    METHOD(second, Release, 2)(second);
    METHOD(folder, Release, 2)(folder);
    if (METHOD(as_item, Property, 12)(as_item, &path) || METHOD(as_item, Release, 2)(as_item))
        ExitProcess(19);
    const Unit *dir = WindowsGetStringRawBuffer(path, 0);
    U32 attr = GetFileAttributesW(dir);
    if (attr == UINT32_MAX || !(attr & 16) ||
        !same(dir, L"C:\\Users\\Default\\AppData\\Local\\Packages\\Example.App_s2ne61n4j7kre\\LocalCache") ||
        WindowsDeleteString(path)) ExitProcess(20);
    METHOD(current, Release, 2)(current);
    METHOD(local, Release, 2)(local);
    METHOD(set, Release, 2)(set);
    void *key, *text, *box;
    uint8_t present, replaced;
    if (WindowsCreateString(L"Test", 4, &key) || METHOD(values, HasKey, 8)(values, key, &present))
        ExitProcess(14);
    if (present) {
        if (METHOD(values, Lookup, 6)(values, key, &box) ||
            METHOD(box, Property, 19)(box, &text) || METHOD(box, Release, 2)(box) ||
            !same(WindowsGetStringRawBuffer(text, 0), L"Persisted") || WindowsDeleteString(text) ||
            METHOD(values, Remove, 11)(values, key) ||
            METHOD(values, Lookup, 6)(values, key, &box) != 0x8000000b || box)
            ExitProcess(15);
    }
    f = factory(L"Windows.Foundation.PropertyValue", property);
    if (WindowsCreateString(L"Persisted", 9, &text) ||
        METHOD(f, Lookup, 18)(f, text, &box) || WindowsDeleteString(text) ||
        METHOD(values, Insert, 10)(values, key, box, &replaced) || replaced ||
        METHOD(values, Insert, 10)(values, key, box, &replaced) || !replaced ||
        METHOD(box, Release, 2)(box) || METHOD(f, Release, 2)(f) ||
        WindowsDeleteString(key) || METHOD(values, Release, 2)(values))
        ExitProcess(16);
    RoUninitialize();
    if (present) ExitProcess(17);
}
void mainCRTStartup(void) {
    union { Id id; unsigned char bytes[400]; } result;
    U32 size = 0;
    int status = GetCurrentPackageId(&size, 0);
    if (status == 15700 && !size) {
        if (GetCurrentPackageFullName(&size, 0) != 15700 ||
            GetCurrentPackageFamilyName(&size, 0) != 15700 ||
            GetCurrentApplicationUserModelId(&size, 0) != 15700 || size)
            ExitProcess(1);
        settings(0);
        ExitProcess(42);
    }
    if (status != 122 || size > sizeof result || size < sizeof(Id) ||
        GetCurrentPackageId(&size, &result)) ExitProcess(2);
    Id *id = &result.id;
    if (id->reserved || id->architecture != 9 || id->version != 0x1000200030004ULL ||
        !same(id->name, L"Example.App") || !same(id->publisher, L"CN=Example") ||
        !same(id->resource, L"") || !same(id->publisher_id, L"s2ne61n4j7kre"))
        ExitProcess(3);
    if (!check(GetCurrentPackageFamilyName, L"Example.App_s2ne61n4j7kre")) ExitProcess(4);
    if (!check(GetCurrentPackageFullName, L"Example.App_1.2.3.4_x64__s2ne61n4j7kre")) ExitProcess(5);
    if (!check(GetCurrentApplicationUserModelId, L"Example.App_s2ne61n4j7kre!Demo")) ExitProcess(6);
    settings(1);
    ExitProcess(0);
}
