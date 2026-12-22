// SPDX-License-Identifier: MIT
// The registry of ntdll, and that Advapi32 stands on it. Only touches a
// disposable key of its own in HKCU.
#include <stddef.h>
#include <stdint.h>
typedef uintptr_t H;
typedef uint16_t W;
typedef unsigned U;
typedef struct { uint16_t length, capacity; const W *buffer; } String;
typedef struct { U length; H root; const String *name; U flags; void *security, *qos; } Attr;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(U);
API(int) VirtualProtect(void *, size_t, U, U *);
API(H) GetModuleHandleW(const W *);
API(void *) GetProcAddress(H, const char *);
API(long) RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
API(long) RegOpenKeyExW(H, const W *, U, U, H *);
API(long) RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API(long) RegGetValueW(H, const W *, const W *, U, U *, void *, U *);
API(long) RegSetValueExW(H, const W *, U, U, const void *, U);
API(long) RegDeleteValueW(H, const W *);
API(long) RegDeleteKeyW(H, const W *);
API(long) RegEnumKeyExW(H, U, W *, U *, U *, W *, U *, U *);
API(long) RegEnumValueW(H, U, W *, U *, U *, U *, void *, U *);
API(long) RegQueryInfoKeyW(H, W *, U *, U *, U *, U *, U *, U *, U *, U *, U *, U *);
API(long) RegFlushKey(H);
API(long) RegCloseKey(H);
API(U) NtOpenKey(H *, U, const Attr *);
API(U) NtCreateKey(H *, U, const Attr *, U, const String *, U, U *);
API(U) NtQueryKey(H, U, void *, U, U *);
API(U) NtEnumerateKey(H, U, U, void *, U, U *);
API(U) NtEnumerateValueKey(H, U, U, void *, U, U *);
API(U) NtQueryValueKey(H, const String *, U, void *, U, U *);
API(U) NtQueryMultipleValueKey(H, void *, U, void *, U *, U *);
API(U) NtSetValueKey(H, const String *, U, U, const void *, U);
API(U) NtDeleteValueKey(H, const String *);
API(U) NtDeleteKey(H);
API(U) NtFlushKey(H);
API(U) NtRenameKey(H, const String *);
API(U) NtSetInformationKey(H, U, const void *, U);
API(U) NtClose(H);

#define USER ((H)0x80000001u)
#define MACHINE ((H)0x80000002u)
enum { OVERFLOW = (int)0x80000005, NO_MORE = (int)0x8000001a, MISSING = (int)0xc0000034 };
#define CHECK(code, ...) do { if (!(__VA_ARGS__)) return code; } while (0)
static U buffer[300];
static U need;

static String text(const W *s) {
    U n = 0;
    while (s[n]) ++n;
    return (String){(uint16_t)(2 * n), (uint16_t)(2 * n + 2), s};
}
static W upper(W c) { return (c >= 'a' && c <= 'z') || c == 0xe9 ? c - 32 : c; }
static int same(const void *a, const W *b, U bytes) {
    const W *p = a;
    U n = 0;
    while (b[n] && 2 * n < bytes && upper(p[n]) == upper(b[n])) ++n;
    return !b[n] && 2 * n == bytes;
}
static U open(H root, const W *path, U access, H *out) {
    String s = text(path);
    Attr a = {sizeof a, root, &s, 0x40, 0, 0};
    return NtOpenKey(out, access, &a);
}

static int native(void) {
    static W path[300];
    H key, sub, other;
    U disp, number = 0x12345678;
    String s = text(L"Software\\WXENtKeys");
    Attr a = {sizeof a, 0, &s, 0x40, 0, 0};
    CHECK(1, !RegOpenKeyExW(USER, L"", 0, 1, &key));
    // What an aborted run left behind
    RegDeleteKeyW(USER, L"Software\\WXENtKeys\\b.c \u00e9");
    RegDeleteKeyW(USER, L"Software\\WXENtKeys\\Alpha");
    RegDeleteKeyW(USER, L"Software\\WXENtKeys");
    // The absolute name leads back to the same hive.
    CHECK(2, NtQueryKey(key, 3, buffer, 2, &need) == 0xc0000023 && NtQueryKey(key, 3, buffer, 4, &need) == (U)OVERFLOW &&
             need == 4 + buffer[0] && !NtQueryKey(key, 3, buffer, sizeof buffer, &need) && need == 4 + buffer[0]);
    U n = buffer[0] / 2;
    for (U i = 0; i < n; ++i) path[i] = ((W *)(buffer + 1))[i];
    CHECK(3, n > 24 && same(path, L"\\Registry\\User\\S-1-22-1-", 48) && !NtClose(key));
    const W *tail = L"\\Software\\WXENtKeys";
    for (U i = 0; (path[n + i] = tail[i]); ++i) {}
    s = text(path);
    CHECK(4, !NtCreateKey(&key, 0x2000000, &a, 0, 0, 0, &disp) && disp == 1); // MAXIMUM_ALLOWED
    CHECK(5, !NtCreateKey(&other, 0xf003f, &a, 0, 0, 0, &disp) && disp == 2 && !NtClose(other));
    CHECK(6, !RegOpenKeyExW(USER, L"software\\wxentkeys", 0, 0x20019, &other) &&
             !NtQueryKey(other, 3, buffer, sizeof buffer, &need) && same(buffer + 1, path, buffer[0]));
    CHECK(7, !NtQueryKey(other, 0, buffer, sizeof buffer, &need) && need == 34 && buffer[3] == 18 &&
             same(buffer + 4, L"WXENtKeys", 18) && buffer[1]);
    // Punctuation in names survives.
    static const W *names[] = {L"b.c \u00e9", L"Alpha"};
    for (U i = 0; i < 2; ++i) {
        String name = text(names[i]);
        Attr child = {sizeof child, key, &name, 0x40, 0, 0};
        CHECK(8, !NtCreateKey(&sub, 0xf003f, &child, 0, 0, 0, &disp) && disp == 1 && !NtClose(sub));
    }
    CHECK(9, open(key, L"\\Alpha", 1, &sub) == 0xc0000033 && open(key, L"Beta", 1, &sub) == (U)MISSING && !sub &&
             open(0, L"\\Nowhere\\Else", 1, &sub) == 0xc000003a && open(0x53ffff00, L"x", 1, &sub) == 0xc0000008);
    int found = 0;
    for (U i = 0; i < 2; ++i) {
        CHECK(10, NtEnumerateKey(other, i, 0, buffer, 16, &need) == (U)OVERFLOW && need == 16 + buffer[3] &&
                  !NtEnumerateKey(other, i, 0, buffer, sizeof buffer, &need) && buffer[1]);
        for (U k = 0; k < 2; ++k)
            if (same(buffer + 4, names[k], buffer[3])) found |= 1 << k;
        CHECK(11, !NtEnumerateKey(other, i, 1, buffer, sizeof buffer, &need) && need == 24 + buffer[5]);
        CHECK(12, !NtEnumerateKey(other, i, 2, buffer, sizeof buffer, &need) && need == 44 && !buffer[5] && !buffer[8]);
    }
    CHECK(13, found == 3 && NtEnumerateKey(other, 2, 0, buffer, sizeof buffer, &need) == (U)NO_MORE);
    String value = text(L"Value"), empty = {0, 0, 0}, none = text(L"None");
    CHECK(14, NtSetValueKey(other, &value, 0, 4, &number, 4) == 0xc0000022 && !NtSetValueKey(key, &value, 0, 4, &number, 4) &&
              !NtSetValueKey(key, &empty, 0, 1, L"dflt", 10));
    CHECK(15, !NtQueryValueKey(other, &value, 0, buffer, sizeof buffer, &need) && need == 22 && buffer[1] == 4 &&
              buffer[2] == 10 && same(buffer + 3, L"Value", 10));
    CHECK(16, !NtQueryValueKey(other, &value, 1, buffer, sizeof buffer, &need) && buffer[1] == 4 && buffer[3] == 4 &&
              buffer[4] == 10 && need == buffer[2] + 4 && *(U *)((char *)buffer + buffer[2]) == number);
    CHECK(17, NtQueryValueKey(other, &value, 2, buffer, 12, &need) == (U)OVERFLOW && need == 16 && buffer[2] == 4 &&
              !NtQueryValueKey(other, &value, 2, buffer, 16, &need) && buffer[3] == number &&
              !NtQueryValueKey(other, &value, 4, buffer, 16, &need) && need == 12 && buffer[0] == 4 && buffer[2] == number &&
              NtQueryValueKey(other, &none, 2, buffer, 16, &need) == (U)MISSING &&
              NtQueryValueKey(other, &value, 9, buffer, 16, &need) == 0xc0000003);
    found = 0;
    for (U i = 0; i < 2; ++i) {
        CHECK(18, !NtEnumerateValueKey(other, i, 1, buffer, sizeof buffer, &need));
        found |= buffer[4] == 10 && buffer[3] == 4 ? 1 : buffer[4] == 0 && buffer[3] == 10 ? 2 : 0;
    }
    CHECK(19, found == 3 && NtEnumerateValueKey(other, 2, 0, buffer, sizeof buffer, &need) == (U)NO_MORE);
    CHECK(20, !NtQueryKey(other, 2, buffer, sizeof buffer, &need) && need == 44 && buffer[5] == 2 && buffer[6] == 10 &&
              buffer[8] == 2 && buffer[9] == 10 && buffer[10] == 10);
    struct { const String *name; U bytes, offset, type; } many[2] = {{&value, 0, 0, 0}, {&empty, 0, 0, 0}};
    U cap = 8;
    CHECK(21, NtQueryMultipleValueKey(other, many, 2, buffer, &cap, &need) == (U)OVERFLOW && need == 18);
    cap = sizeof buffer;
    CHECK(22, !NtQueryMultipleValueKey(other, many, 2, buffer, &cap, &need) && cap == 18 && buffer[0] == number &&
              many[1].offset == 8 && many[1].bytes == 10 && many[1].type == 1);
    U tags = 7;
    CHECK(23, !NtSetInformationKey(key, 5, &tags, 4) && !NtQueryKey(key, 7, buffer, 4, &need) && buffer[0] == 7 &&
              !NtQueryKey(other, 7, buffer, 4, &need) && !buffer[0]);
    String fresh = text(L"Gamma");
    CHECK(24, !open(key, L"Alpha", 0xf003f, &sub) && !NtRenameKey(sub, &fresh) &&
              !NtQueryKey(sub, 0, buffer, sizeof buffer, &need) && same(buffer + 4, L"Gamma", buffer[3]) &&
              open(key, L"Alpha", 1, &(H){0}) == (U)MISSING);
    CHECK(25, NtDeleteKey(other) == 0xc0000022 && NtDeleteKey(key) == 0xc0000022 && !NtDeleteKey(sub) && !NtClose(sub) &&
              open(key, L"Gamma", 1, &sub) == (U)MISSING);
    CHECK(26, !open(key, names[0], 0x10000, &sub) && !NtDeleteKey(sub) && !NtClose(sub));
    CHECK(27, NtDeleteValueKey(other, &value) == 0xc0000022 && !NtDeleteValueKey(key, &value) &&
              NtDeleteValueKey(key, &value) == (U)MISSING && !NtFlushKey(key));
    CHECK(28, !NtDeleteKey(key) && !NtClose(key) && !NtClose(other) && NtClose(other) == 0xc0000008 &&
              open(0, path, 1, &key) == (U)MISSING);
    // The classes of a user are part of HKCU\Software.
    CHECK(29, !RegCreateKeyExW(USER, L"Software\\Classes\\WXENtKeys", 0, 0, 0, 0xf003f, 0, &key, 0) && !RegCloseKey(key));
    tail = L"_Classes\\WXENtKeys";
    for (U i = 0; (path[n + i] = tail[i]); ++i) {}
    CHECK(30, !open(0, path, 0x10000, &key) && !NtDeleteKey(key) && !NtClose(key));
    return 0;
}

#ifdef _WIN64
API(U) NtDuplicateObject(H, H, H, H *, U, U, U);
API(U) NtQueryObject(H, U, void *, U, U *);
API(U) NtOpenKeyTransacted(H *, U, const Attr *, H);
API(U) NtCreateKeyTransacted(H *, U, const Attr *, U, const String *, U, H, U *);
API(H) CreateTransaction(void *, const void *, U, U, U, U, const W *);
API(int) CommitTransaction(H);
API(int) CloseHandle(H);
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
static int objects(void) {
    const H self = ~(H)0;
    H key, copy, t;
    String *name = (String *)buffer;
    CHECK(110, !RegCreateKeyExW(USER, L"Software\\WXENtObjects", 0, 0, 0, 0xf003f, 0, &key, 0));
    CHECK(111, NtQueryObject(key, 1, 0, 0, &need) == 0xc0000004 && need > 60 &&
               !NtQueryObject(key, 1, buffer, need, &need) && need == 18u + name->length &&
               same(name->buffer + name->length / 2 - 12, L"WXENtObjects", 24));
    CHECK(112, !NtQueryObject(key, 2, buffer, sizeof buffer, &need) && same(name->buffer, L"Key", name->length) &&
               !NtQueryObject(key, 0, buffer, 56, &need) && buffer[1] == 0xf003f);
    // The same rights, fewer rights, and a move
    CHECK(113, !NtDuplicateObject(self, key, self, &copy, 0, 0, 2) && copy != key &&
               !RegSetValueExW(copy, L"V", 0, 4, &(U){3}, 4) && !NtClose(copy));
    CHECK(114, !NtDuplicateObject(self, key, self, &copy, 0x20019, 0, 0) &&
               RegSetValueExW(copy, L"V", 0, 4, &(U){3}, 4) == 5 && !NtDuplicateObject(self, copy, self, &t, 0, 0, 3) &&
               NtClose(copy) == 0xc0000008 && !NtClose(t) && NtDuplicateObject(self, t, self, &copy, 0, 0, 2) == 0xc0000008);
    // A file has the name of its volume.
    H file = CreateFileW(L"C:\\Windows\\WXENtObject.tmp", 0xc0010000, 7, 0, 2, 0x04000000, 0);
    CHECK(115, file != self && !NtQueryObject(file, 1, buffer, sizeof buffer, &need) &&
               same(name->buffer, L"\\Device\\HarddiskVolume", 44) &&
               same(name->buffer + name->length / 2 - 24, L"\\Windows\\WXENtObject.tmp", 48) &&
               !NtQueryObject(file, 2, buffer, sizeof buffer, &need) && same(name->buffer, L"File", 8) && CloseHandle(file));
    // A transacted key appears with the commit.
    String leaf = text(L"Child");
    Attr a = {sizeof a, key, &leaf, 0x40, 0, 0};
    U disp;
    t = CreateTransaction(0, 0, 0, 0, 0, 0, 0);
    CHECK(116, t != self && NtOpenKeyTransacted(&copy, 0xf003f, &a, t) == (U)MISSING && !copy);
    CHECK(117, !NtCreateKeyTransacted(&copy, 0xf003f, &a, 0, 0, 0, t, &disp) && disp == 1 &&
               open(key, L"Child", 1, &(H){0}) == (U)MISSING && !NtClose(copy) && CommitTransaction(t) && CloseHandle(t) &&
               !open(key, L"Child", 0x10000, &copy) && !NtDeleteKey(copy) && !NtClose(copy));
    CHECK(118, !NtDeleteKey(key) && !NtClose(key));
    return 0;
}
#endif

// Replace the first bytes of a function, as hooking libraries do.
static U hook(const char *name, unsigned words, uint8_t saved[8]) {
    uint8_t *p = GetProcAddress(GetModuleHandleW(L"ntdll.dll"), name);
    U old;
    if (!p || !VirtualProtect(p, 8, 0x40, &old)) return 1;
    for (U i = 0; i < 8; ++i) saved[i] = p[i];
    static const uint8_t code[] = {0xb8, 0x54, 0, 0, 0xc0}; // mov eax, STATUS_FILE_LOCK_CONFLICT
    for (U i = 0; i < 5; ++i) ((volatile uint8_t *)p)[i] = code[i];
    ((volatile uint8_t *)p)[5] = sizeof(void *) == 8 ? 0xc3 : 0xc2;
    ((volatile uint8_t *)p)[6] = (uint8_t)(4 * words);
    ((volatile uint8_t *)p)[7] = 0;
    return 0;
}
static void unhook(const char *name, const uint8_t saved[8]) {
    uint8_t *p = GetProcAddress(GetModuleHandleW(L"ntdll.dll"), name);
    for (U i = 0; i < 8; ++i) ((volatile uint8_t *)p)[i] = saved[i];
}
static int hooked(void) {
    static const struct { const char *name; U words; } list[] = {
        {"NtOpenKeyEx", 4}, {"NtCreateKey", 7}, {"NtQueryValueKey", 6}, {"NtQueryValueKey", 6}, {"NtSetValueKey", 6},
        {"NtEnumerateKey", 6}, {"NtEnumerateValueKey", 6}, {"NtQueryKey", 5}, {"NtDeleteValueKey", 2},
        {"NtFlushKey", 1}, {"NtDeleteKey", 1}, {"NtClose", 1}};
    H key, sub;
    CHECK(40, !RegCreateKeyExW(USER, L"Software\\WXENtHooks\\Sub", 0, 0, 0, 0xf003f, 0, &sub, 0) && !RegCloseKey(sub) &&
              !RegOpenKeyExW(USER, L"Software\\WXENtHooks", 0, 0xf003f, &key) &&
              !RegSetValueExW(key, L"V", 0, 4, &(U){9}, 4));
    for (U i = 0; i < sizeof list / sizeof *list; ++i) {
        uint8_t saved[8];
        W name[64];
        U units = 64, bytes = sizeof buffer;
        long err = 0;
        CHECK(41, !hook(list[i].name, list[i].words, saved));
        switch (i) {
        case 0: err = RegOpenKeyExW(USER, L"Software", 0, 1, &sub); break;
        case 1: err = RegCreateKeyExW(key, L"New", 0, 0, 0, 1, 0, &sub, 0); break;
        case 2: err = RegQueryValueExW(key, L"V", 0, 0, buffer, &bytes); break;
        case 3: err = RegGetValueW(key, L"", L"V", 0xffff, 0, buffer, &bytes); break;
        case 4: err = RegSetValueExW(key, L"V", 0, 4, buffer, 4); break;
        case 5: err = RegEnumKeyExW(key, 0, name, &units, 0, 0, 0, 0); break;
        case 6: err = RegEnumValueW(key, 0, name, &units, 0, 0, 0, 0); break;
        case 7: err = RegQueryInfoKeyW(key, 0, 0, 0, &units, 0, 0, 0, 0, 0, 0, 0); break;
        case 8: err = RegDeleteValueW(key, L"V"); break;
        case 9: err = RegFlushKey(key); break;
        case 10: err = RegDeleteKeyW(key, L"Sub"); break;
        case 11: err = RegCloseKey(key); break;
        }
        unhook(list[i].name, saved);
        CHECK(50 + (int)i, err == 33);
    }
    CHECK(70, !RegDeleteKeyW(key, L"Sub") && !RegCloseKey(key) && !RegDeleteKeyW(USER, L"Software\\WXENtHooks"));
    return 0;
}

// Lists of a predefined key continue, and both views have their own names.
static int lists(void) {
    W name[256];
    U count = 0, units, total;
    CHECK(80, !RegQueryInfoKeyW(MACHINE, 0, 0, 0, &total, 0, 0, 0, 0, 0, 0, 0));
    while (units = 256, !RegEnumKeyExW(MACHINE, count, name, &units, 0, 0, 0, 0)) ++count;
    CHECK(81, count && count == total);
    H key;
    // One control set, under its number and as the current one
    String current = text(L"Current");
    CHECK(83, !open(0, L"\\Registry\\Machine\\SYSTEM\\Select", 0x20019, &key) &&
              !NtQueryValueKey(key, &current, 2, buffer, 20, &need) && buffer[1] == 4 && buffer[3] == 1 && !NtClose(key));
    CHECK(84, !RegCreateKeyExW(MACHINE, L"SYSTEM\\ControlSet001\\Control\\WXENtKeys", 0, 0, 0, 3, 0, &key, 0) &&
              !RegCloseKey(key) && !RegDeleteKeyW(MACHINE, L"System\\CurrentControlSet\\Control\\WXENtKeys") &&
              RegOpenKeyExW(MACHINE, L"SYSTEM\\ControlSet001\\Control\\WXENtKeys", 0, 1, &key) == 2);
    long err = RegOpenKeyExW(MACHINE, L"Software\\Microsoft", 0, 0x20219, &key); // KEY_WOW64_32KEY
    if (err == 2) return 0;
    CHECK(82, !err && !NtQueryKey(key, 3, buffer, sizeof buffer, &need) &&
              same(buffer + 1, L"\\Registry\\Machine\\Software\\Wow6432Node\\Microsoft", buffer[0]) && !NtClose(key));
    return 0;
}

void mainCRTStartup(void) {
    int err = native();
#ifdef _WIN64
    if (!err) err = objects();
#endif
    if (!err) err = hooked();
    if (!err) err = lists();
    ExitProcess((U)err);
}
