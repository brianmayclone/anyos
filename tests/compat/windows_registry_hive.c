// SPDX-License-Identifier: MIT
// Registry files, tree copies, renames and enumeration for PE32 and PE32+.
// Exit code 0 is success, otherwise the failing line.
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport)
#ifdef _WIN64
typedef unsigned long long H;
#define CALL
#else
typedef unsigned H;
#define CALL __stdcall
#endif
API __declspec(noreturn) void CALL ExitProcess(U);
API H CALL CreateFileW(const W *, U, U, void *, U, U, H);
API int CALL ReadFile(H, void *, U, U *, void *);
API int CALL WriteFile(H, const void *, U, U *, void *);
API int CALL CloseHandle(H);
API int CALL DeleteFileW(const W *);
API U CALL SetFilePointer(H, int, int *, U);
API long CALL RegOpenKeyExW(H, const W *, U, U, H *);
API long CALL RegCloseKey(H);
API long CALL RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
API long CALL RegSetValueExW(H, const W *, U, U, const void *, U);
API long CALL RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API long CALL RegEnumKeyExW(H, U, W *, U *, U *, W *, U *, void *);
API long CALL RegEnumValueW(H, U, W *, U *, U *, U *, void *, U *);
API long CALL RegQueryInfoKeyW(H, W *, U *, U *, U *, U *, U *, U *, U *, U *, U *, void *);
API long CALL RegDeleteTreeW(H, const W *);
API long CALL RegDeleteKeyW(H, const W *);
API long CALL RegRestoreKeyW(H, const W *, U);
API long CALL RegSaveKeyExW(H, const W *, void *, U);
API long CALL RegCopyTreeW(H, const W *, H);
API long CALL RegRenameKey(H, const W *, const W *);
API long CALL RegSetKeyValueW(H, const W *, const W *, U, const void *, U);
API long CALL RegDeleteKeyValueW(H, const W *, const W *);
API long CALL RegOpenCurrentUser(U, H *);
API long CALL RegFlushKey(H);
API long CALL RegLoadAppKeyW(const W *, H *, U, U, U);
#define CHECK(c) do { if (!(c)) ExitProcess(__LINE__); } while (0)
#define MACHINE ((H)(int)0x80000002)
#define ALL 0xf003f
#define FILE L"C:\\registry-hive.tmp"
#define APP_FILE L"C:\\registry-app.tmp"
enum { MANY = 1100, BIG = 40000 };
static unsigned char big[BIG], back[BIG];

static H key(H parent, const W *name) {
    H h = 0;
    CHECK(!RegCreateKeyExW(parent, name, 0, 0, 0, ALL, 0, &h, 0) && h);
    return h;
}
static void number(W *out, U n) {
    for (int i = 4; i--; n /= 10) out[i] = '0' + n % 10;
    out[4] = 0;
}
static U count(H h, U *values) {
    U keys = 0;
    CHECK(!RegQueryInfoKeyW(h, 0, 0, 0, &keys, 0, 0, values, 0, 0, 0, 0));
    return keys;
}
static const W *const long_name = L"{a.b} (c.d) [e.f] {a.b} (c.d) [e.f] {a.b} (c.d) [e.f] {a.b} (c.d) [e.f] {a.b}";

// Names come back as they were written. Searches ignore the case.
static int listed(H h, int values, const W *want) {
    for (U i = 0;; ++i) {
        W name[128];
        U n = 128, j = 0;
        if (values ? RegEnumValueW(h, i, name, &n, 0, 0, 0, 0) : RegEnumKeyExW(h, i, name, &n, 0, 0, 0, 0)) return 0;
        while (want[j] && name[j] == want[j]) ++j;
        if (!want[j] && !name[j]) return 1;
    }
}
static void check_tree(H root) {
    CHECK(listed(root, 0, L"Many") && listed(root, 0, L"Third") && listed(root, 0, L"text/html \x416"));
    CHECK(listed(root, 1, L"big") && listed(root, 1, L"empty") && listed(root, 1, long_name));
    CHECK(!RegQueryValueExW(root, L"BIG", 0, 0, 0, 0));
    U values, type, bytes, v = 0;
    CHECK(count(root, &values) == 3 && values == 4);
    bytes = 4;
    CHECK(!RegQueryValueExW(root, L"", 0, &type, &v, &bytes) && type == 4 && bytes == 4 && v == 0x12345678);
    bytes = BIG;
    CHECK(!RegQueryValueExW(root, L"big", 0, &type, back, &bytes) && type == 3 && bytes == BIG);
    for (U i = 0; i < BIG; ++i) CHECK(back[i] == big[i]);
    CHECK(!RegQueryValueExW(root, L"empty", 0, &type, 0, &bytes) && type == 1 && !bytes);
    W text[8];
    bytes = sizeof text;
    CHECK(!RegQueryValueExW(root, long_name, 0, &type, text, &bytes) && type == 2 && bytes == 8 && text[2] == 0x20ac);
    H h, sub;
    CHECK(!RegOpenKeyExW(root, L"text/html \x416", 0, 0x20019, &h));
    CHECK(!RegOpenKeyExW(h, L"Deep\\Er", 0, 0x20019, &sub) && !RegCloseKey(sub) && !RegCloseKey(h));
    // Each index once, in one pass, although changes happen elsewhere.
    CHECK(!RegOpenKeyExW(root, L"Many", 0, ALL, &h));
    CHECK(count(h, &values) == MANY && !values);
    static unsigned char seen[MANY];
    for (U i = 0; i < MANY; ++i) seen[i] = 0;
    for (U i = 0; i <= MANY; ++i) {
        W name[8];
        U n = 2;
        long err = RegEnumKeyExW(h, i, name, &n, 0, 0, 0, 0);
        if (i == MANY) { CHECK(err == 259); break; }
        CHECK(err == 234);
        n = 8;
        CHECK(!RegEnumKeyExW(h, i, name, &n, 0, 0, 0, 0) && n == 4);
        U at = (name[0] - '0') * 1000 + (name[1] - '0') * 100 + (name[2] - '0') * 10 + name[3] - '0';
        CHECK(at < MANY && !seen[at]++);
    }
    CHECK(!RegCloseKey(h));
}

void start(void) {
    for (U i = 0; i < BIG; ++i) big[i] = (unsigned char)(i * 7 + (i >> 8));
    DeleteFileW(FILE);
    H base = key(MACHINE, L"SOFTWARE\\anyOS hive test");
    CHECK(!RegDeleteTreeW(base, 0));
    H a = key(base, L"First"), h = key(a, L"text/html \x416\\Deep\\Er");
    CHECK(!RegCloseKey(h));
    U v = 0x12345678;
    CHECK(!RegSetValueExW(a, 0, 0, 4, &v, 4) && !RegSetValueExW(a, L"big", 0, 3, big, BIG));
    CHECK(!RegSetValueExW(a, L"empty", 0, 1, 0, 0) && !RegSetValueExW(a, long_name, 0, 2, L"%a\x20ac", 8));
    CHECK(!RegCloseKey(key(a, L"Third")));
    H many = key(a, L"Many");
    for (U i = 0; i < MANY; ++i) {
        W name[8];
        number(name, i);
        CHECK(!RegCloseKey(key(many, name)));
    }
    CHECK(!RegCloseKey(many));
    check_tree(a);

    CHECK(RegSaveKeyExW(a, FILE, 0, 3) == 87 && !RegSaveKeyExW(a, FILE, 0, 1) && RegSaveKeyExW(a, FILE, 0, 1) == 183);
    // The keys of a program's own hive live in memory.
    H app;
    DeleteFileW(APP_FILE);
    CHECK(!RegSaveKeyExW(a, APP_FILE, 0, 1) && !RegLoadAppKeyW(APP_FILE, &app, ALL, 0, 0));
    check_tree(app);
    CHECK(!RegCloseKey(key(app, L"Mixed Case")) && !RegSetValueExW(app, L"ViewFactory", 0, 4, &v, 4));
    CHECK(!RegSetValueExW(app, L"VIEWFACTORY", 0, 4, &v, 4) && listed(app, 1, L"ViewFactory"));
    CHECK(listed(app, 0, L"Mixed Case") && !RegCloseKey(app) && !RegLoadAppKeyW(APP_FILE, &app, ALL, 0, 0));
    CHECK(listed(app, 1, L"ViewFactory") && listed(app, 0, L"Mixed Case") && !RegCloseKey(app));
    DeleteFileW(APP_FILE);
    H b = key(base, L"Second");
    CHECK(!RegSetKeyValueW(b, L"Old\\Key", L"x", 4, &v, 4));
    CHECK(!RegRestoreKeyW(b, FILE, 8));
    CHECK(RegOpenKeyExW(b, L"Old", 0, 0x20019, &h) == 2);
    check_tree(b);

    // A damaged cell fails without touching the key.
    H f = CreateFileW(FILE, 0xc0000000, 0, 0, 3, 0, 0);
    U got = 0, zero = 0;
    CHECK(f != (H)-1 && SetFilePointer(f, 4096 + 36, 0, 0) == 4096 + 36);
    unsigned char bin[4096];
    CHECK(ReadFile(f, bin, sizeof bin, &got, 0) && got == sizeof bin);
    U at = 0;
    while (at < sizeof bin - 1 && (bin[at] != 'v' || bin[at + 1] != 'k')) ++at;
    CHECK(at < sizeof bin - 1 && SetFilePointer(f, 4096 + 36 + at, 0, 0) && WriteFile(f, &zero, 2, &got, 0) && CloseHandle(f));
    CHECK(RegRestoreKeyW(b, FILE, 8) == 1009);
    check_tree(b);
    CHECK(DeleteFileW(FILE) && RegRestoreKeyW(b, FILE, 8) == 2);
    CHECK(!RegDeleteTreeW(b, 0) && count(b, &v) == 0 && !v);

    CHECK(!RegCopyTreeW(base, L"First", b));
    check_tree(b);
    CHECK(RegCopyTreeW(base, 0, b) == 87);
    // The open handle follows its key.
    CHECK(RegRenameKey(base, L"First", L"Second") == 5 && RegRenameKey(base, L"First", L"a\\b") == 87);
    CHECK(!RegRenameKey(base, L"First", L"A longer name"));
    check_tree(a);
    CHECK(listed(base, 0, L"A longer name") && listed(base, 0, L"Second"));
    CHECK(RegOpenKeyExW(base, L"First", 0, 0x20019, &h) == 2);
    CHECK(!RegOpenKeyExW(base, L"A longer name\\Many\\0042", 0, 0x20019, &h) && !RegCloseKey(h));
    CHECK(!RegDeleteKeyValueW(base, L"Second", L"big") && RegQueryValueExW(b, L"big", 0, 0, 0, 0) == 2);

    // Deleting entry 0 repeatedly empties a key.
    CHECK(!RegOpenKeyExW(b, L"Many", 0, ALL, &h));
    for (U i = 0; i < 20; ++i) {
        W name[8];
        U n = 8;
        CHECK(!RegEnumKeyExW(h, 0, name, &n, 0, 0, 0, 0) && !RegDeleteKeyW(h, name));
    }
    CHECK(count(h, &v) == MANY - 20 && !RegCloseKey(h));
    CHECK(!RegOpenCurrentUser(0x20019, &h) && h && !RegCloseKey(h));
    // The parent handle's own rights do not limit how a child is opened.
    H narrow;
    CHECK(!RegOpenKeyExW(MACHINE, L"SOFTWARE\\anyOS hive test", 0, 0x20006, &narrow));
    CHECK(!RegOpenKeyExW(narrow, L"A longer name", 0, 0x20019, &h) && !RegCloseKey(h) && !RegCloseKey(narrow));
    CHECK(!RegOpenKeyExW(MACHINE, L"SOFTWARE\\anyOS hive test", 0, 0x20019, &narrow));
    CHECK(!RegCreateKeyExW(narrow, L"From a reader", 0, 0, 0, ALL, 0, &h, 0) && !RegCloseKey(h) && !RegCloseKey(narrow));
    CHECK(!RegFlushKey(b) && !RegFlushKey(MACHINE) && RegFlushKey((H)1) == 6);
    CHECK(!RegCloseKey(a) && !RegCloseKey(b) && !RegCloseKey(base));
    CHECK(!RegDeleteTreeW(MACHINE, L"SOFTWARE\\anyOS hive test"));
    ExitProcess(0);
}
