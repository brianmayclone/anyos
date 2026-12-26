// SPDX-License-Identifier: MIT
// Synthetic desktop package query. Exit 42 denotes an ordinary unpackaged launch.
// "register FULLNAME" enters a package in C:\Program Files\WindowsApps in the
// repository of the user, "unregister FULLNAME" removes it.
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
__declspec(dllimport) int GetCurrentPackagePath(U32 *, Unit *);
__declspec(dllimport) int GetPackagePathByFullName(const Unit *, U32 *, Unit *);
__declspec(dllimport) int GetPackageFamilyName(uintptr_t, U32 *, Unit *);
__declspec(dllimport) int GetPackageFullName(uintptr_t, U32 *, Unit *);
__declspec(dllimport) int GetApplicationUserModelId(uintptr_t, U32 *, Unit *);
__declspec(dllimport) uintptr_t OpenProcess(U32, int, U32);
__declspec(dllimport) U32 GetCurrentProcessId(void);
__declspec(dllimport) int CloseHandle(uintptr_t);
__declspec(dllimport) const Unit *GetCommandLineW(void);
__declspec(dllimport) long RegCreateKeyExW(uintptr_t, const Unit *, U32, Unit *, U32, U32, void *, uintptr_t *, U32 *);
__declspec(dllimport) long RegSetValueExW(uintptr_t, const Unit *, U32, U32, const void *, U32);
__declspec(dllimport) long RegDeleteKeyW(uintptr_t, const Unit *);
__declspec(dllimport) long RegCloseKey(uintptr_t);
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
static const Unit repository[] =
    L"Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages\\";
static const Unit folder[] = L"C:\\Program Files\\WindowsApps\\";
static const Unit *find_word(const Unit *line, const Unit *word) {
    for (; *line; ++line) {
        U32 n = 0;
        while (word[n] && line[n] == word[n]) ++n;
        if (!word[n]) return line + n;
    }
    return 0;
}
static U32 join(Unit *out, const Unit *a, const Unit *b) {
    U32 n = 0;
    while (*a) out[n++] = *a++;
    while (*b && *b != ' ' && *b != '"' && n < 299) out[n++] = *b++;
    out[n] = 0;
    return n * 2 + 2;
}
static void registration(void) {
    const Unit *line = GetCommandLineW(), *gone = find_word(line, L" unregister "), *full = find_word(line, L" register ");
    if (!gone && !full) return;
    Unit key[300], path[300], name[300];
    join(key, repository, gone ? gone : full);
    if (gone) ExitProcess(RegDeleteKeyW(0x80000001u, key) ? 30 : 0);
    U32 bytes = join(path, folder, full), id = join(name, L"", full);
    uintptr_t h;
    if (RegCreateKeyExW(0x80000001u, key, 0, 0, 0, 2, 0, &h, 0) ||
        RegSetValueExW(h, L"PackageRootFolder", 0, 1, path, bytes) ||
        RegSetValueExW(h, L"PackageID", 0, 1, name, id) || RegCloseKey(h)) ExitProcess(31);
    ExitProcess(0);
}
// The same questions about a process, asked with a handle of this one.
static uintptr_t process;
static int family(U32 *n, Unit *out) { return GetPackageFamilyName(process, n, out); }
static int full(U32 *n, Unit *out) { return GetPackageFullName(process, n, out); }
static int application(U32 *n, Unit *out) { return GetApplicationUserModelId(process, n, out); }
void mainCRTStartup(void) {
    registration();
    process = OpenProcess(0x1000, 0, GetCurrentProcessId()); // PROCESS_QUERY_LIMITED_INFORMATION
    if (!process) ExitProcess(20);
    union { Id id; unsigned char bytes[400]; } result;
    U32 size = 0;
    int status = GetCurrentPackageId(&size, 0);
    if (status == 15700 && !size) {
        if (GetCurrentPackageFullName(&size, 0) != 15700 ||
            GetCurrentPackageFamilyName(&size, 0) != 15700 ||
            GetCurrentPackagePath(&size, 0) != 15700 ||
            GetCurrentApplicationUserModelId(&size, 0) != 15700 || size)
            ExitProcess(1);
        if (family(&size, 0) != 15700 || full(&size, 0) != 15700 || application(&size, 0) != 15700 || size)
            ExitProcess(21);
        if (GetPackageFullName(process, 0, 0) != 87 || CloseHandle(process) == 0 ||
            GetPackageFullName(0, &size, 0) != 6) ExitProcess(22);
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
    if (!check(family, L"Example.App_s2ne61n4j7kre") || !check(full, L"Example.App_1.2.3.4_x64__s2ne61n4j7kre") ||
        !check(application, L"Example.App_s2ne61n4j7kre!Demo")) ExitProcess(23);
    static const Unit root[] = L"C:\\Program Files\\WindowsApps\\Example.App_1.2.3.4_x64__s2ne61n4j7kre";
    if (!check(GetCurrentPackagePath, root)) ExitProcess(7);
    Unit path[200];
    size = 200;
    if (GetPackagePathByFullName(L"Example.App_1.2.3.4_x64__s2ne61n4j7kre", &size, path) || !same(path, root))
        ExitProcess(8);
    size = 200;
    if (GetPackagePathByFullName(L"Missing.App_1.2.3.4_x64__s2ne61n4j7kre", &size, path) != 1168 ||
        GetPackagePathByFullName(L"Example.App", &size, path) != 87) ExitProcess(9);
    settings(1);
    ExitProcess(0);
}
