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
// Values around the size that is read at once, with a query for the size only
// and with a buffer that is one byte too small.
static uint8_t sent[5000], got[5000];
static void sizes(void) {
    static const U list[] = {0, 1, 4, 503, 504, 505, 507, 508, 509, 512, 513, 1024, 4096, 5000};
    uintptr_t h;
    for (U i = 0; i < sizeof sent; ++i) sent[i] = (uint8_t)(i * 7 + (i >> 8));
    CHECK(!RegCreateKeyExW(user, L"Software\\WxeSp\\Sizes", 0, 0, 0, 0x2001f, 0, &h, 0));
    for (U i = 0; i < sizeof list / sizeof *list; ++i) {
        U n = list[i], bytes = 0, type = 0;
        CHECK(!RegSetValueExW(h, L"v", 0, 3, sent, n));
        CHECK(!RegQueryValueExW(h, L"v", 0, &type, 0, &bytes) && type == 3 && bytes == n);
        if (n) {
            bytes = n - 1;
            CHECK(RegQueryValueExW(h, L"v", 0, 0, got, &bytes) == 234 && bytes == n);
        }
        for (U k = 0; k < sizeof got; ++k) got[k] = 0xa5;
        bytes = sizeof got;
        CHECK(!RegQueryValueExW(h, L"v", 0, &type, got, &bytes) && type == 3 && bytes == n);
        for (U k = 0; k < sizeof got; ++k) CHECK(got[k] == (k < n ? sent[k] : 0xa5));
    }
    CHECK(!RegCloseKey(h));
}
// Keys that are there, that are missing at each depth, and volatile ones.
static long open(uintptr_t root, const W *text) {
    uintptr_t h;
    long error = RegOpenKeyExW(root, text, 0, 0x20019, &h);
    if (!error) CHECK(!RegCloseKey(h));
    return error;
}
static void places(void) {
    uintptr_t h, inner;
    CHECK(!RegCreateKeyExW(user, L"Software\\WxeSp\\A\\B", 0, 0, 0, 0x2001f, 0, &h, 0));
    CHECK(!RegCreateKeyExW(h, L"T\\U", 0, 0, 1, 0x2001f, 0, &inner, 0)); // REG_OPTION_VOLATILE
    CHECK(!open(user, L"Software\\WxeSp\\A") && !open(user, L"Software\\WxeSp\\A\\B"));
    CHECK(!open(user, L"Software\\WxeSp\\A\\B\\T") && !open(user, L"software\\wxesp\\a\\b\\t\\u"));
    CHECK(!open(h, L"T") && !open(h, L"T\\U") && !open(inner, L""));
    CHECK(open(user, L"Software\\WxeSp\\A\\X") == 2 && open(user, L"Software\\WxeSp\\X\\B") == 2);
    CHECK(open(user, L"Software\\WxeSp\\A\\B\\T\\X") == 2 && open(h, L"X\\U") == 2 && open(h, L"T\\X\\Y") == 2);
    CHECK(!open((uintptr_t)(intptr_t)(int32_t)0x80000002, L"SOFTWARE\\Microsoft"));
    CHECK(!RegCloseKey(inner) && !RegCloseKey(h));
}
void mainCRTStartup(void) {
    RegDeleteTreeW(user, L"Software\\WxeSp");
    sizes();
    places();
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
    for (U i = 0; i < KEYS; ++i) {
        name(i, 0);
        path[PATH] = 'X';
        CHECK(!read());
        path[PATH] = 'K';
    }
    report("1000 keys missing: ", start);
    start = GetTickCount();
    CHECK(!RegDeleteTreeW(user, L"Software\\WxeSp"));
    report("deleted: ", start);
    name(5, 1);
    CHECK(!read());
    ExitProcess(0);
}
