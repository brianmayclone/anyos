// SPDX-License-Identifier: MIT
// Writes, reads and removes keys the way that RegisterTypeLib does it, and
// prints the time for each step. Exit code 0 if all values are right.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef uint16_t W;
API(long) RegCreateKeyExW(uintptr_t, const W *, U, W *, U, U, const void *, uintptr_t *, U *);
API(long) RegOpenKeyExW(uintptr_t, const W *, U, U, uintptr_t *);
API(long) RegSetValueExW(uintptr_t, const W *, U, U, const void *, U);
API(long) RegQueryValueExW(uintptr_t, const W *, U *, U *, void *, U *);
API(long) RegDeleteTreeW(uintptr_t, const W *);
API(long) RegCloseKey(uintptr_t);
API(U) GetTickCount(void);
API(uintptr_t) GetStdHandle(U);
API(int) WriteFile(uintptr_t, const void *, U, U *, void *);
API(void) ExitProcess(unsigned);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
enum { KEYS = 1000, PATH = 15 }; // the digits of the key start there
static const uintptr_t user = (uintptr_t)(intptr_t)(int32_t)0x80000001;
static W path[64] = L"Software\\WxeSp\\K00000\\ProxyStubClsid32";
static W data[] = L"{00020424-0000-0000-C000-000000000046}";

static void report(const char *what, U start) {
    char line[64];
    U n = 0, ms = GetTickCount() - start, digits = 1;
    while (what[n]) line[n] = what[n], ++n;
    for (U v = ms; v >= 10; v /= 10) ++digits;
    for (U i = digits; i; --i, ms /= 10) line[n + i - 1] = (char)('0' + ms % 10);
    n += digits;
    line[n++] = ' ', line[n++] = 'm', line[n++] = 's', line[n++] = '\r', line[n++] = '\n';
    WriteFile(GetStdHandle((U)-11), line, n, &n, 0);
}
static void name(U key, int inner) {
    for (U i = 5; i; --i, key /= 10) path[PATH + i] = (W)('0' + key % 10);
    path[PATH + 6] = inner ? '\\' : 0;
}
static int write(void) {
    uintptr_t h;
    if (RegCreateKeyExW(user, path, 0, 0, 0, 0x20006, 0, &h, 0)) return 0;
    long error = RegSetValueExW(h, 0, 0, 1, data, sizeof data);
    return !RegCloseKey(h) && !error;
}
static int read(void) {
    uintptr_t h;
    W text[64];
    U bytes = sizeof text, type;
    if (RegOpenKeyExW(user, path, 0, 0x20019, &h)) return 0;
    long error = RegQueryValueExW(h, 0, 0, &type, text, &bytes);
    return !RegCloseKey(h) && !error && type == 1 && bytes == sizeof data && text[36] == data[36] && text[37] == '}';
}
void mainCRTStartup(void) {
    RegDeleteTreeW(user, L"Software\\WxeSp");
    U start = GetTickCount();
    for (U i = 0; i < KEYS; ++i) {
        name(i, 0);
        CHECK(write());
        name(i, 1);
        CHECK(write());
        if (i == KEYS / 4 - 1) report("first 500 values: ", start);
    }
    report("2000 values: ", start);
    start = GetTickCount();
    for (U i = 0; i < KEYS; ++i) {
        name(i, 1);
        CHECK(write());
    }
    report("1000 values again: ", start);
    start = GetTickCount();
    data[36] = '7'; // same size, other text
    for (U i = 0; i < KEYS; ++i) {
        name(i, 1);
        CHECK(write());
    }
    report("1000 values changed: ", start);
    start = GetTickCount();
    for (U i = 0; i < KEYS; ++i) {
        name(i, 1);
        CHECK(read());
    }
    report("1000 values read: ", start);
    start = GetTickCount();
    CHECK(!RegDeleteTreeW(user, L"Software\\WxeSp"));
    report("deleted: ", start);
    name(5, 1);
    CHECK(!read());
    ExitProcess(0);
}
