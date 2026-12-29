// SPDX-License-Identifier: MIT
// What the registry keeps, and in which order it lists it.
//   registry_store.exe write   makes keys that stay
//   registry_store.exe check   finds them, also after a restart, removes them
//   registry_store.exe always  changes keys until the computer loses its power
//   registry_store.exe verify  tells which of these changes are left. They have
//                              to be the first ones, without a gap.
//   registry_store.exe full    fills the disk and changes keys until that fails
//   registry_store.exe kept    after a restart: finds them, gives the room back
//   registry_store.exe reopen  checks a deleted handle after the name is reused
#include <stdint.h>
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport)
API long __stdcall RegOpenKeyExW(H, const W *, unsigned, unsigned, H *);
API long __stdcall RegCreateKeyExW(H, const W *, unsigned, W *, unsigned, unsigned, void *, H *, unsigned *);
API long __stdcall RegCloseKey(H);
API long __stdcall RegFlushKey(H);
API long __stdcall RegSetValueExW(H, const W *, unsigned, unsigned, const void *, unsigned);
API long __stdcall RegQueryValueExW(H, const W *, unsigned *, unsigned *, void *, unsigned *);
API long __stdcall RegDeleteValueW(H, const W *);
API long __stdcall RegDeleteTreeW(H, const W *);
API long __stdcall RegRenameKey(H, const W *, const W *);
API long __stdcall RegEnumKeyExW(H, unsigned, W *, unsigned *, unsigned *, W *, unsigned *, void *);
API long __stdcall RegEnumValueW(H, unsigned, W *, unsigned *, unsigned *, unsigned *, void *, unsigned *);
API long __stdcall RegQueryInfoKeyW(H, W *, unsigned *, unsigned *, unsigned *, unsigned *, unsigned *, unsigned *,
                                   unsigned *, unsigned *, unsigned *, void *);
API H __stdcall CreateFileW(const W *, unsigned, unsigned, void *, unsigned, unsigned, H);
API int __stdcall SetFilePointerEx(H, int64_t, int64_t *, unsigned);
API int __stdcall SetEndOfFile(H);
API int __stdcall CloseHandle(H);
API int __stdcall DeleteFileW(const W *);
API unsigned __stdcall GetLastError(void);
API int __stdcall MoveFileExW(const W *, const W *, unsigned);
API W *__stdcall GetCommandLineW(void);
API H __stdcall GetStdHandle(unsigned);
API int __stdcall WriteFile(H, const void *, unsigned, unsigned *, void *);
API __declspec(noreturn) void __stdcall ExitProcess(unsigned);

enum { MANY = 700, LARGE = 300000 };
static const H USER = 0x80000001u;
static const W PATH[] = L"Software\\WXEStoreProbe";
static uint8_t large[LARGE], found[LARGE];
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static void number(W *out, const W *head, unsigned n) {
    while (*head) *out++ = *head++;
    for (unsigned d = 1000; d; d /= 10) *out++ = '0' + n / d % 10;
    *out = 0;
}
static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static void fill(void) {
    for (unsigned i = 0; i < LARGE; ++i) large[i] = (uint8_t)(i * 31 + (i >> 8));
}

static void write(void) {
    H key, child;
    unsigned made, bytes;
    W name[64], other[64];
    RegDeleteTreeW(USER, PATH);
    CHECK(!RegCreateKeyExW(USER, PATH, 0, 0, 0, 0xf003f, 0, &key, &made) && made == 1);
    // Keys arrive backwards, values too. Keys are listed by name, values as they came.
    for (unsigned i = MANY; i--;) {
        number(name, L"Key ", i);
        CHECK(!RegCreateKeyExW(key, name, 0, 0, 0, 0xf003f, 0, &child, &made) && made == 1 && !RegCloseKey(child));
        number(name, L"value ", i);
        CHECK(!RegSetValueExW(key, name, 0, 4, &i, 4));
    }
    unsigned seven = 7;
    CHECK(!RegSetValueExW(key, L"VALUE 0699", 0, 4, &seven, 4)); // keeps its place and its spelling
    CHECK(!RegSetValueExW(key, L"Large", 0, 3, large, LARGE));
    CHECK(!RegSetValueExW(key, L"", 0, 1, L"default", 16));
    // Too small a buffer tells the size.
    bytes = 100;
    CHECK(RegQueryValueExW(key, L"large", 0, 0, found, &bytes) == 234 && bytes == LARGE);
    // Another name keeps everything below, and the old one is free.
    CHECK(!RegCreateKeyExW(key, L"Old\\Deep\\Deeper", 0, 0, 0, 0xf003f, 0, &child, 0));
    CHECK(!RegSetValueExW(child, L"x", 0, 1, L"y", 4) && !RegCloseKey(child));
    CHECK(!RegRenameKey(key, L"Old", L"New") && RegOpenKeyExW(key, L"Old", 0, 1, &child) == 2);
    CHECK(!RegOpenKeyExW(key, L"new\\DEEP\\deeper", 0, 1, &child) && !RegCloseKey(child));
    // Whoever still has a deleted key open hears that.
    CHECK(!RegCreateKeyExW(key, L"Short", 0, 0, 0, 0xf003f, 0, &child, 0) && !RegSetValueExW(child, L"x", 0, 4, &made, 4));
    CHECK(!RegDeleteTreeW(key, L"Short") && RegSetValueExW(child, L"x", 0, 4, &made, 4) == 1018);
    bytes = 4;
    CHECK(RegQueryValueExW(child, L"x", 0, 0, &made, &bytes) == 1018 && RegDeleteValueW(child, L"x") == 1018);
    CHECK(!RegCloseKey(child));
    // Removing from the end while listing
    CHECK(!RegCreateKeyExW(key, L"Gone", 0, 0, 0, 0xf003f, 0, &child, 0));
    for (unsigned i = 0; i < 300; ++i) {
        number(name, L"g", i);
        CHECK(!RegSetValueExW(child, name, 0, 4, &i, 4));
    }
    for (unsigned i = 300; i--;) {
        unsigned units = 64;
        number(other, L"g", i);
        CHECK(!RegEnumValueW(child, i, name, &units, 0, 0, 0, 0) && same(name, other) && !RegDeleteValueW(child, name));
    }
    unsigned units = 64;
    CHECK(RegEnumValueW(child, 0, name, &units, 0, 0, 0, 0) == 259 && !RegCloseKey(child));
    CHECK(!RegFlushKey(key) && !RegCloseKey(key));
}

static void check(void) {
    H key, child;
    unsigned keys, values, units, bytes, type, data;
    W name[64], other[64];
    CHECK(!RegOpenKeyExW(USER, PATH, 0, 0xf003f, &key));
    CHECK(!RegQueryInfoKeyW(key, 0, 0, 0, &keys, 0, 0, &values, 0, 0, 0, 0) && keys == MANY + 2 && values == MANY + 2);
    for (unsigned i = 0; i < keys; ++i) {
        units = 64;
        CHECK(!RegEnumKeyExW(key, i, name, &units, 0, 0, 0, 0));
        if (i) number(other, L"Key ", i - 1);
        CHECK(same(name, !i ? L"Gone" : i == keys - 1 ? L"New" : other));
    }
    units = 64;
    CHECK(RegEnumKeyExW(key, keys, name, &units, 0, 0, 0, 0) == 259);
    for (unsigned i = 0; i < MANY; ++i) {
        units = 64;
        bytes = 4;
        number(other, L"value ", MANY - 1 - i);
        CHECK(!RegEnumValueW(key, i, name, &units, 0, &type, &data, &bytes) && same(name, other));
        CHECK(type == 4 && bytes == 4 && data == (i ? MANY - 1 - i : 7));
    }
    bytes = LARGE;
    CHECK(!RegQueryValueExW(key, L"LARGE", 0, &type, found, &bytes) && type == 3 && bytes == LARGE);
    for (unsigned i = 0; i < LARGE; ++i) CHECK(found[i] == large[i]);
    CHECK(!RegOpenKeyExW(key, L"New\\Deep\\Deeper", 0, 1, &child));
    bytes = 4;
    CHECK(!RegQueryValueExW(child, L"X", 0, &type, &data, &bytes) && data == 'y' && !RegCloseKey(child));
    CHECK(!RegCloseKey(key) && !RegDeleteTreeW(USER, PATH) && RegOpenKeyExW(USER, PATH, 0, 1, &key) == 2);
    // Nobody gets to the files themselves, or moves their folder.
    static const W *const files[] = {L"Z:\\System\\var\\wxe\\registry\\machine", L"C:\\..\\registry\\machine"};
    for (unsigned i = 0; i < 2; ++i) CHECK(CreateFileW(files[i], 0x80000000u, 7, 0, 3, 0, 0) == (H)-1);
    CHECK(!MoveFileExW(L"Z:\\System\\var\\wxe\\registry", L"Z:\\System\\var\\wxe\\moved", 0));
}

static void tell(const char *head, unsigned n) {
    char line[64], *p = line;
    while (*head) *p++ = *head++;
    for (unsigned d = 100000; d; d /= 10) *p++ = (char)('0' + n / d % 10);
    *p++ = '\n';
    WriteFile(GetStdHandle((unsigned)-11), line, (unsigned)(p - line), &n, 0);
}

// Keep this independent of the keys used by the restart tests.
static void reopen(void) {
    static const W path[] = L"Software\\WXEReopenProbe";
    H old, replacement;
    unsigned made, initial = 11, seven = 7, current = 42, result = 0, type = 0, bytes = sizeof result;
    CHECK(!RegCreateKeyExW(USER, path, 0, 0, 0, 0xf003f, 0, &old, &made) && made == 1);
    CHECK(!RegSetValueExW(old, L"x", 0, 4, &initial, sizeof initial));
    CHECK(!RegDeleteTreeW(USER, path));
    CHECK(RegQueryValueExW(old, L"x", 0, 0, &result, &bytes) == 1018);
    CHECK(!RegCreateKeyExW(USER, path, 0, 0, 0, 0xf003f, 0, &replacement, &made) && made == 1);
    CHECK(!RegSetValueExW(replacement, L"x", 0, 4, &current, sizeof current));

    // Exercise all three operations even if the first one unexpectedly succeeds.
    bytes = sizeof result;
    long query = RegQueryValueExW(old, L"x", 0, 0, &result, &bytes);
    unsigned observed = result;
    long set = RegSetValueExW(old, L"x", 0, 4, &seven, sizeof seven);
    unsigned after = 0, kind = 0, size = sizeof after;
    long middle = RegQueryValueExW(replacement, L"x", 0, &kind, &after, &size);
    int unchanged = !middle && kind == 4 && size == sizeof after && after == current;
    long remove = RegDeleteValueW(old, L"x");
    CHECK(!RegCloseKey(old));
    bytes = sizeof result;
    result = 0;
    long readback = RegQueryValueExW(replacement, L"x", 0, &type, &result, &bytes);
    CHECK(!RegCloseKey(replacement) && !RegDeleteTreeW(USER, path));
    if (query != 1018 || set != 1018 || remove != 1018 || !unchanged || readback ||
        type != 4 || bytes != sizeof result || result != current) {
        tell("old query: ", query);
        if (!query) tell("old value: ", observed);
        tell("old set: ", set);
        tell("new query after set: ", middle);
        if (!middle) {
            tell("type after set: ", kind);
            tell("bytes after set: ", size);
            tell("value after set: ", after);
        }
        tell("old delete: ", remove);
        tell("new query: ", readback);
        if (!readback) tell("new value: ", result);
    }
    tell("registry reopen bits ", 8 * sizeof(H));
    CHECK(query == 1018);
    CHECK(set == 1018);
    CHECK(unchanged);
    CHECK(remove == 1018);
    CHECK(!readback && type == 4 && bytes == sizeof result && result == current);
}

static const W POWER[] = L"Software\\WXEPowerProbe";
static void step(W *out, unsigned n) {
    const W *head = L"Step ";
    while (*head) *out++ = *head++;
    for (unsigned d = 100000; d; d /= 10) *out++ = '0' + n / d % 10;
    *out = 0;
}
// Step i makes key i, then writes i to one value and to another one.
static void always(void) {
    H key, child;
    W name[64];
    unsigned begin = 0, bytes = 4;
    CHECK(!RegCreateKeyExW(USER, POWER, 0, 0, 0, 0xf003f, 0, &key, 0));
    // Goes on after the last complete step.
    if (!RegQueryValueExW(key, L"Second", 0, 0, &begin, &bytes)) ++begin;
    for (unsigned i = begin; i < 900000; ++i) {
        step(name, i);
        CHECK(!RegCreateKeyExW(key, name, 0, 0, 0, 0xf003f, 0, &child, 0));
        CHECK(!RegSetValueExW(child, L"Data", 0, 3, large + i % 200000, 100 + i % 1000) && !RegCloseKey(child));
        CHECK(!RegSetValueExW(key, L"First", 0, 4, &i, 4) && !RegSetValueExW(key, L"Second", 0, 4, &i, 4));
        if (i % 50) continue;
        CHECK(!RegFlushKey(key));
        tell("on the disk: ", i);
    }
}
static void verify(void) {
    H key, child;
    W name[64], other[64];
    unsigned keys, first = ~0u, second = ~0u, bytes = 4, units, type;
    CHECK(!RegOpenKeyExW(USER, POWER, 0, 0xf003f, &key));
    CHECK(!RegQueryInfoKeyW(key, 0, 0, 0, &keys, 0, 0, 0, 0, 0, 0, 0) && keys);
    CHECK(!RegQueryValueExW(key, L"First", 0, 0, &first, &bytes));
    CHECK(!RegQueryValueExW(key, L"Second", 0, 0, &second, &bytes));
    CHECK((first == second || first == second + 1) && (keys == first + 1 || (keys == first + 2 && first == second)));
    for (unsigned i = 0; i < keys; ++i) {
        units = 64;
        step(other, i);
        CHECK(!RegEnumKeyExW(key, i, name, &units, 0, 0, 0, 0) && same(name, other));
        CHECK(!RegOpenKeyExW(key, name, 0, 1, &child));
        bytes = LARGE;
        long err = RegQueryValueExW(child, L"Data", 0, &type, found, &bytes);
        if (err == 2 && i == first + 1) continue; // the key came, its value did not
        CHECK(!err && type == 3 && bytes == 100 + i % 1000);
        for (unsigned j = 0; j < bytes; ++j) CHECK(found[j] == large[i % 200000 + j]);
        CHECK(!RegCloseKey(child));
    }
    tell("left: ", first);
    unsigned done = 1;
    CHECK(!RegSetValueExW(key, L"After", 0, 4, &done, 4) && !RegFlushKey(key) && !RegCloseKey(key));
}

static const W FULL[] = L"Software\\WXEFullProbe";
static const W FILL[] = L"C:\\Windows\\Temp\\fill.bin";
// Leaves no room on the disk, then changes the registry until it refuses.
static void full(void) {
    static unsigned char block[1 << 20];
    H key, child, file = CreateFileW(FILL, 0x40000000u, 0, 0, 2, 0x80, 0);
    W name[64];
    unsigned done, n = 0, bytes = 4, type, small;
    long err = 0;
    CHECK(file != (H)-1);
    // The registry of this user is there before.
    CHECK(!RegCreateKeyExW(USER, FULL, 0, 0, 0, 0xf003f, 0, &key, 0));
    int64_t end = 0;
    for (int64_t more = 1ll << 36; more >= 1 << 20; more /= 2)
        if (SetFilePointerEx(file, end + more, 0, 0) && SetEndOfFile(file)) end += more;
    CHECK(SetFilePointerEx(file, end, 0, 0));
    for (unsigned size = sizeof block; size >= 512; size /= 2)
        while (WriteFile(file, block, size, &done, 0) && done == size) {}
    // Not about this file: closing it can tell that its last bytes had no room.
    if (!CloseHandle(file)) tell("closing the large file failed: ", GetLastError());
    for (; n < 100000; ++n) {
        step(name, n);
        if ((err = RegCreateKeyExW(key, name, 0, 0, 0, 0xf003f, 0, &child, 0))) break;
        err = RegSetValueExW(child, L"Data", 0, 3, large + n, 100 + n % 1000);
        CHECK(!RegCloseKey(child));
        if (err) break;
    }
    tell("until it was full: ", n);
    CHECK(err == 112 && n > 10 && !RegFlushKey(key)); // ERROR_DISK_FULL
    for (unsigned i = 0; i < n; ++i) {
        step(name, i);
        CHECK(!RegOpenKeyExW(key, name, 0, 1, &child));
        bytes = LARGE;
        CHECK(!RegQueryValueExW(child, L"Data", 0, &type, found, &bytes) && bytes == 100 + i % 1000 && !RegCloseKey(child));
        for (unsigned j = 0; j < bytes; ++j) CHECK(found[j] == large[i + j]);
    }
    // Something can still go, and then there is room for something else.
    step(name, n);
    err = RegDeleteTreeW(key, name);
    CHECK(!err || err == 2);
    for (unsigned i = n / 2; i < n; ++i) {
        step(name, i);
        CHECK(!RegDeleteTreeW(key, name));
    }
    CHECK(!RegFlushKey(key));
    small = n / 2;
    CHECK(!RegSetValueExW(key, L"Left", 0, 4, &small, 4) && !RegFlushKey(key) && !RegCloseKey(key));
}
// After a restart, with the disk still full
static void kept(void) {
    H key, child;
    W name[64], other[64];
    unsigned left = 0, keys, bytes = 4, type, units;
    CHECK(!RegOpenKeyExW(USER, FULL, 0, 0xf003f, &key));
    CHECK(!RegQueryValueExW(key, L"Left", 0, 0, &left, &bytes) && left);
    CHECK(!RegQueryInfoKeyW(key, 0, 0, 0, &keys, 0, 0, 0, 0, 0, 0, 0) && keys == left);
    for (unsigned i = 0; i < left; ++i) {
        units = 64;
        step(other, i);
        CHECK(!RegEnumKeyExW(key, i, name, &units, 0, 0, 0, 0) && same(name, other));
        CHECK(!RegOpenKeyExW(key, name, 0, 1, &child));
        bytes = LARGE;
        CHECK(!RegQueryValueExW(child, L"Data", 0, &type, found, &bytes) && bytes == 100 + i % 1000 && !RegCloseKey(child));
        for (unsigned j = 0; j < bytes; ++j) CHECK(found[j] == large[i + j]);
    }
    CHECK(DeleteFileW(FILL));
    CHECK(!RegSetValueExW(key, L"Large", 0, 3, large, LARGE) && !RegFlushKey(key) && !RegCloseKey(key));
    CHECK(!RegDeleteTreeW(USER, FULL));
    tell("kept: ", left);
}

void __stdcall entry(void) {
    const W *command = GetCommandLineW();
    while (*command) ++command;
    fill();
    if (command[-1] == 'e') write(); // write
    else if (command[-1] == 'n') reopen();
    else if (command[-1] == 's') always();
    else if (command[-1] == 'y') verify();
    else if (command[-1] == 'l') full();
    else if (command[-1] == 't') kept();
    else check();
    ExitProcess(0);
}
