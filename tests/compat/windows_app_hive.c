// SPDX-License-Identifier: MIT
// RegLoadAppKey: a private hive in a file, shared between processes and kept
// when a process ends. Started with an argument it is the second process.
// Exit 0, or the line.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(U);
API(int) TerminateProcess(H, U);
API(U) GetLastError(void);
API(const W *) GetCommandLineW(void);
API(U) GetModuleFileNameW(H, W *, U);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, U *, H *);
API(U) WaitForSingleObject(H, U);
API(int) GetExitCodeProcess(H, U *);
API(int) CloseHandle(H);
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
API(int) ReadFile(H, void *, U, U *, void *);
API(int) WriteFile(H, const void *, U, U *, void *);
API(int) DeleteFileW(const W *);
API(U) GetTickCount(void);
API(long) RegLoadAppKeyW(const W *, H *, U, U, U);
API(long) RegOpenKeyExW(H, const W *, U, U, H *);
API(long) RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
API(long) RegSetValueExW(H, const W *, U, U, const void *, U);
API(long) RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API(long) RegDeleteValueW(H, const W *);
API(long) RegDeleteTreeW(H, const W *);
API(long) RegDeleteKeyW(H, const W *);
API(long) RegRenameKey(H, const W *, const W *);
API(long) RegEnumKeyExW(H, U, W *, U *, U *, W *, U *, void *);
API(long) RegQueryInfoKeyW(H, W *, U *, U *, U *, U *, U *, U *, U *, U *, U *, void *);
API(long) RegFlushKey(H);
API(long) RegCloseKey(H);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define FILE L"C:\\app-hive-test.bin"
enum { ALL = 0xf003f, READ = 0x20019, KEYS = 300, VALUES = 40, BIG = 70000 };
static unsigned char big[BIG], back[BIG];

static H key(H parent, const W *name, U options) {
    H h = 0;
    CHECK(!RegCreateKeyExW(parent, name, 0, 0, options, ALL, 0, &h, 0) && h);
    return h;
}
static U number(H h, const W *name) {
    U v = 0, type = 0, bytes = 4;
    return RegQueryValueExW(h, name, 0, &type, &v, &bytes) || type != 4 || bytes != 4 ? ~0u : v;
}
static void label(W out[8], U n) {
    out[0] = 'k', out[1] = (W)('0' + n / 100), out[2] = (W)('0' + n / 10 % 10), out[3] = (W)('0' + n % 10), out[4] = 0;
}
static U signature(void) {
    U sign = 0, got = 0;
    H f = CreateFileW(FILE, 0x80000000u, 7, 0, 3, 0, 0);
    if (f == (H)-1) return 0;
    CHECK(ReadFile(f, &sign, 4, &got, 0) && CloseHandle(f));
    return got == 4 ? sign : 0;
}
static U run(const W *arg) {
    static W line[600];
    U n = 0, code = 0, start[32] = {0};
    H process[4];
    line[n++] = '"';
    n += GetModuleFileNameW(0, line + n, 500);
    line[n++] = '"';
    line[n++] = ' ';
    while (*arg) line[n++] = *arg++;
    line[n] = 0;
    start[0] = sizeof(void *) == 8 ? 104 : 68;
    CHECK(CreateProcessW(0, line, 0, 0, 0, 0, 0, 0, start, process));
    CHECK(!WaitForSingleObject(process[0], 60000) && GetExitCodeProcess(process[0], &code));
    CloseHandle(process[0]);
    CloseHandle(process[1]);
    return code;
}

static void check_tree(H root) {
    U subkeys, values;
    H h;
    CHECK(!RegOpenKeyExW(root, L"Many", 0, READ, &h));
    CHECK(!RegQueryInfoKeyW(h, 0, 0, 0, &subkeys, 0, 0, &values, 0, 0, 0, 0) && subkeys == KEYS && !values);
    for (U i = 0; i < KEYS; i += 37) {
        W name[8], text[8];
        U n = 8;
        H sub;
        label(name, i);
        CHECK(!RegEnumKeyExW(h, i, text, &n, 0, 0, 0, 0) && n == 4 && (text[1] == name[1] && text[3] == name[3]));
        CHECK(!RegOpenKeyExW(h, name, 0, READ, &sub));
        for (U v = 0; v < VALUES; ++v) {
            label(text, v);
            CHECK(number(sub, text) == i * 1000 + v);
        }
        RegCloseKey(sub);
    }
    RegCloseKey(h);
    U type, bytes = BIG;
    CHECK(!RegQueryValueExW(root, L"Big one", 0, &type, back, &bytes) && type == 3 && bytes == BIG);
    for (U i = 0; i < BIG; ++i) CHECK(back[i] == (unsigned char)(i * 7 + (i >> 8)));
}

static void second(W mode) {
    H root;
    CHECK(!RegLoadAppKeyW(FILE, &root, ALL, 0, 0));
    if (mode == 's') { // while the first process has it open
        CHECK(number(root, L"shared") == 5);
        U v = 6;
        CHECK(!RegSetValueExW(root, L"shared", 0, 4, &v, 4));
        CHECK(RegLoadAppKeyW(FILE, &root, ALL, 1, 0) == 183);
        ExitProcess(7);
    }
    U v = mode; // ends without closing the key
    CHECK(!RegSetValueExW(root, L"left", 0, 4, &v, 4));
    if (mode == 't') TerminateProcess((H)-1, 7);
    ExitProcess(7);
}

void start(void) {
    const W *line = GetCommandLineW(), *last = line;
    for (; *line; ++line)
        if (*line == ' ' && line[1] == '#') last = line + 2;
    if (last != GetCommandLineW()) second(*last);

    H root = 1, again, h;
    for (U i = 0; i < BIG; ++i) big[i] = (unsigned char)(i * 7 + (i >> 8));
    DeleteFileW(FILE);
    CHECK(RegLoadAppKeyW(0, &root, ALL, 0, 0) == 87 && RegLoadAppKeyW(FILE, &root, ALL, 2, 0) == 87);
    CHECK(RegLoadAppKeyW(L"C:\\no such directory\\x.bin", &root, ALL, 0, 0) && !root);
    U zero = 0x20202020, got;
    H f = CreateFileW(FILE, 0x40000000, 0, 0, 2, 0, 0);
    CHECK(WriteFile(f, &zero, 4, &got, 0) && CloseHandle(f));
    CHECK(RegLoadAppKeyW(FILE, &root, ALL, 0, 0) && signature() == zero);
    DeleteFileW(FILE);

    CHECK(!RegLoadAppKeyW(FILE, &root, ALL, 0, 0) && root && signature() == 0x66676572);
    U t = GetTickCount(), v;
    H many = key(root, L"Many", 0);
    for (U i = 0; i < KEYS; ++i) {
        W name[8];
        label(name, KEYS - 1 - i);
        h = key(many, name, 0);
        for (U n = 0; n < VALUES; ++n) {
            label(name, n);
            v = (KEYS - 1 - i) * 1000 + n;
            CHECK(!RegSetValueExW(h, name, 0, 4, &v, 4));
        }
        CHECK(!RegCloseKey(h));
    }
    t = GetTickCount() - t;
    CHECK(t < 20000);
    CHECK(!RegCloseKey(many) && !RegSetValueExW(root, L"Big one", 0, 3, big, 10));
    CHECK(!RegSetValueExW(root, L"Big one", 0, 3, big, BIG));
    check_tree(root);

    // Volatile keys work and stay out of the file.
    many = key(root, L"Passing", 1);
    CHECK(!RegCloseKey(key(many, L"Below", 1)) && !RegCloseKey(many));
    CHECK(RegCreateKeyExW(root, L"Passing\\Stored", 0, 0, 0, ALL, 0, &h, 0) == 1021);
    // Deleting and renaming
    v = 3;
    h = key(root, L"Old\\Inner", 0);
    CHECK(!RegSetValueExW(h, L"x", 0, 4, &v, 4) && !RegSetValueExW(h, L"y", 0, 4, &v, 4));
    CHECK(!RegDeleteValueW(h, L"y") && RegDeleteValueW(h, L"y") == 2 && !RegCloseKey(h));
    CHECK(!RegRenameKey(root, L"Old", L"New name") && RegOpenKeyExW(root, L"Old", 0, READ, &h) == 2);
    CHECK(!RegOpenKeyExW(root, L"New name\\Inner", 0, READ, &h) && number(h, L"x") == 3 && !RegCloseKey(h));
    CHECK(RegDeleteKeyW(root, L"New name") == 5);
    many = key(root, L"Gone\\A\\B", 0);
    CHECK(!RegDeleteTreeW(root, L"Gone") && RegOpenKeyExW(root, L"Gone", 0, READ, &h) == 2);
    CHECK(RegSetValueExW(many, L"late", 0, 4, &v, 4) && !RegCloseKey(many));

    // The same hive again, here and in another process
    v = 5;
    CHECK(!RegLoadAppKeyW(FILE, &again, READ, 0, 0) && !RegSetValueExW(root, L"shared", 0, 4, &v, 4));
    CHECK(number(again, L"shared") == 5 && RegSetValueExW(again, L"shared", 0, 4, &v, 4) == 5);
    CHECK(RegLoadAppKeyW(FILE, &h, ALL, 1, 0) == 183);
    U code = run(L"#s");
    CHECK(code == 7 && number(again, L"shared") == 6);
    CHECK(!RegFlushKey(root) && !RegCloseKey(root) && !RegCloseKey(again));
    code = run(L"#e");
    CHECK(code == 7);

    // What came back from the file
    CHECK(!RegLoadAppKeyW(FILE, &root, ALL, 1, 0) && RegLoadAppKeyW(FILE, &h, READ, 0, 0) == 183);
    CHECK(number(root, L"left") == 'e' && number(root, L"shared") == 6);
    CHECK(RegOpenKeyExW(root, L"Passing", 0, READ, &h) == 2);
    CHECK(!RegOpenKeyExW(root, L"New name\\Inner", 0, READ, &h) && !RegCloseKey(h));
    check_tree(root);
    CHECK(!RegCloseKey(root));
    CHECK(run(L"#t") == 7);
    CHECK(!RegLoadAppKeyW(FILE, &root, READ, 0, 0) && number(root, L"left") == 't' && !RegCloseKey(root));
    CHECK(DeleteFileW(FILE));
    ExitProcess(0);
}
