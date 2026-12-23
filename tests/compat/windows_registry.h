// SPDX-License-Identifier: MIT
// Shared PE32/PE32+ probe of filesystem and built-in registry inventories.
#pragma once
#include <stddef.h>
#include <stdint.h>
typedef uintptr_t TestKey;
#define REGIMPORT __declspec(dllimport) long __stdcall
REGIMPORT RegGetValueW(TestKey, const uint16_t *, const uint16_t *, unsigned, unsigned *, void *, unsigned *);
REGIMPORT RegOpenKeyExA(TestKey, const char *, unsigned, unsigned, TestKey *);
REGIMPORT RegOpenKeyA(TestKey, const char *, TestKey *);
REGIMPORT RegOpenKeyExW(TestKey, const uint16_t *, unsigned, unsigned, TestKey *);
REGIMPORT RegCreateKeyExA(TestKey, const char *, unsigned, char *, unsigned,
                          unsigned, void *, TestKey *, unsigned *);
REGIMPORT RegCreateKeyExW(TestKey, const uint16_t *, unsigned, uint16_t *, unsigned,
                          unsigned, void *, TestKey *, unsigned *);
REGIMPORT RegSetValueExA(TestKey, const char *, unsigned, unsigned, const void *, unsigned);
REGIMPORT RegSetValueExW(TestKey, const uint16_t *, unsigned, unsigned, const void *, unsigned);
REGIMPORT RegDeleteValueW(TestKey, const uint16_t *);
REGIMPORT RegCloseKey(TestKey);
REGIMPORT RegQueryInfoKeyA(TestKey, char *, unsigned *, unsigned *, unsigned *, unsigned *,
                           unsigned *, unsigned *, unsigned *, unsigned *, unsigned *, unsigned *);
REGIMPORT RegQueryInfoKeyW(TestKey, uint16_t *, unsigned *, unsigned *, unsigned *, unsigned *,
                           unsigned *, unsigned *, unsigned *, unsigned *, unsigned *, unsigned *);
REGIMPORT RegEnumValueW(TestKey, unsigned, uint16_t *, unsigned *, unsigned *, unsigned *, void *, unsigned *);
REGIMPORT RegEnumKeyW(TestKey, unsigned, uint16_t *, unsigned);
REGIMPORT RegEnumKeyA(TestKey, unsigned, char *, unsigned);
REGIMPORT RegEnumKeyExA(TestKey, unsigned, char *, unsigned *, unsigned *, char *, unsigned *, unsigned *);
REGIMPORT RegEnumKeyExW(TestKey, unsigned, uint16_t *, unsigned *, unsigned *, uint16_t *, unsigned *, unsigned *);
#undef REGIMPORT

__declspec(dllimport) unsigned __stdcall CLSIDFromString(const uint16_t *, uint8_t *);
__declspec(dllimport) unsigned __stdcall CLSIDFromProgID(const uint16_t *, uint8_t *);

static int class_matches(const uint8_t *id) {
    static const uint8_t bytes[] = {0x67, 0x45, 0x23, 0x01, 0xab, 0x89, 0xef, 0xcd,
                                    0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef};
    for (unsigned i = 0; i < sizeof(bytes); ++i)
        if (id[i] != bytes[i])
            return 0;
    return 1;
}

static int test_class_names(void) {
    static const uint16_t value[] = L"{01234567-89aB-CDEF-0123-456789abcdef}";
    static const uint16_t name[] = L"WXEProbe.Test.1";
    static const uint16_t path[] = L"Software\\Classes\\WXEProbe.Test.1\\CLSID";
    TestKey user = (TestKey)(int32_t)0x80000001u;
    TestKey key;
    uint8_t id[16];
    if (CLSIDFromString(value, id) || !class_matches(id) || CLSIDFromString(NULL, id))
        return 164;
    for (unsigned i = 0; i < sizeof(id); ++i)
        if (id[i])
            return 165;
    if (CLSIDFromString(value, NULL) != 0x80070057 ||
        CLSIDFromString(L"{01234567-89AB-CDEF-0123-456789abcdex}", id) != 0x800401f3 ||
        CLSIDFromString(L"{01234567-89AB-CDEF-0123-456789abcdef}x", id) != 0x800401f3 ||
        CLSIDFromProgID(L"Class\\CLSID", id) != 0x800401f3 ||
        CLSIDFromProgID(L"9Bad.Name", id) != 0x800401f3)
        return 166;
    if (CLSIDFromProgID(L"WXEProbe.Unregistered", id) != 0x80040154 ||
        RegOpenKeyExW(user, L"Software\\Classes\\WXEProbe.Unregistered", 0, 1, &key) != 2)
        return 167;
    if (RegCreateKeyExW(user, path, 0, NULL, 0, 3, NULL, &key, NULL) ||
        RegSetValueExW(key, NULL, 0, 1, value, sizeof(value)) ||
        CLSIDFromProgID(L"wxeprobe.test.1", id) || !class_matches(id) ||
        CLSIDFromString(name, id) || !class_matches(id))
        return 168;
    if (RegSetValueExW(key, NULL, 0, 4, value, 4) || CLSIDFromProgID(name, id) != 0x800401f3 ||
        RegSetValueExW(key, NULL, 0, 1, L"broken", 14) || CLSIDFromProgID(name, id) != 0x800401f3 ||
        RegDeleteValueW(key, NULL) || RegCloseKey(key) || CLSIDFromProgID(name, id) != 0x80040154)
        return 169;
    return 0;
}

static int test_enumeration(TestKey key) {
    unsigned n = 8, cls = 1, written[2];
    uint16_t name[8], kind[1];
    if (RegEnumKeyExW(key, 0, name, &n, NULL, kind, &cls, written) ||
        n != 7 || cls || kind[0] || name[0] != 'S' || name[3] != '.' || name[7] ||
        RegEnumKeyExW(key, 1, name, &n, NULL, NULL, NULL, NULL) != 259)
        return 135;
    char child[8], class_name = 42;
    unsigned stamp[2], cap = 8, class_cap = 1;
    if (RegEnumKeyW(key, 0, name, 7) != 234 || RegEnumKeyW(key, 0, name, 8) ||
        RegEnumKeyA(key, 0, child, 7) != 234 || RegEnumKeyA(key, 0, child, 8) ||
        RegEnumKeyA(key, 1, child, 8) != 259 ||
        RegEnumKeyExA(key, 0, child, &cap, NULL, &class_name, &class_cap, stamp) ||
        cap != 7 || child[0] != 'S' || child[3] != '.' || child[7] || class_name || class_cap ||
        stamp[0] != written[0] || stamp[1] != written[1])
        return 136;
    n = 3;
    if (RegEnumKeyExW(key, 0, name, &n, NULL, NULL, NULL, NULL) != 234)
        return 136;
    unsigned seen = 0;
    for (unsigned i = 0; i < 2; ++i) {
        unsigned bytes = 0, type = 0;
        n = 8;
        if (RegEnumValueW(key, i, name, &n, NULL, &type, NULL, &bytes) || n >= 8 || name[n])
            return 137;
        if (!n) {
            if (type != 3 || bytes)
                return 138;
            seen |= 1;
            continue;
        }
        if (n != 6 || name[0] != 0xd83d || name[1] != 0xde00 || name[2] != '.' ||
            name[3] != 'X' || type != 1 || bytes != 12)
            return 139;
        uint16_t text[6];
        text[0] = 123;
        if (RegEnumValueW(key, i, name, &n, NULL, NULL, NULL, NULL) != 234)
            return 140;
        n = 8;
        bytes = 2;
        if (RegEnumValueW(key, i, name, &n, NULL, NULL, text, &bytes) != 234 ||
            bytes != 12 || text[0] != 123)
            return 141;
        n = 8;
        if (RegEnumValueW(key, i, name, &n, NULL, NULL, text, &bytes) ||
            bytes != 12 || text[0] != 'a' || text[4] != 'S' || text[5])
            return 142;
        seen |= 2;
    }
    if (seen != 3 || RegEnumValueW(key, 2, name, &n, NULL, NULL, NULL, NULL) != 259 ||
        RegEnumValueW(key, 0, name, &n, NULL, NULL, name, NULL) != 87)
        return 143;
    return 0;
}

static int test_temporary_keys(void) {
    TestKey user = (TestKey)(int32_t)0x80000001u, key, sub;
    unsigned disposition, children = 0, n = 20, stamp[2];
    uint16_t name[20];
    if (RegCreateKeyExW(user, L"Software\\WXE Test\\Boot", 0, NULL, 0, 15, NULL, &key, NULL) ||
        RegCreateKeyExW(key, L"Temporary\\Child", 0, NULL, 1, 3, NULL, &sub, NULL) ||
        RegSetValueExW(sub, L"Number", 0, 4, &n, 4) || RegCloseKey(sub))
        return 223;
    unsigned value = 99, bytes = 4, kind = 0;
    const uint16_t *child = L"Temporary\\Child";
    if (RegGetValueW(key, child, L"Number", 0x20000002, NULL, &value, &bytes) != 1630 || value)
        return 226;
    bytes = 2;
    if (RegGetValueW(key, child, L"Number", 16, &kind, &value, &bytes) != 234 ||
        bytes != 4 || kind != 4 || value)
        return 227;
    if (RegGetValueW(key, child, L"Number", 16, &kind, &value, &bytes) || value != 20)
        return 228;
    // Everything at once, as MAPI asks for its profiles
    char class_name[8] = "x";
    unsigned all[8] = {sizeof class_name, 9, 9, 9, 9, 9, 9, 9}, written[2];
    if (RegQueryInfoKeyA(key, class_name, all, NULL, all + 1, all + 2, all + 3, all + 4, all + 5, all + 6, all + 7, written) ||
        class_name[0] || all[0] || all[3] || all[7])
        return 229;
    if (RegQueryInfoKeyW(key, NULL, NULL, NULL, &children, NULL, NULL, NULL, NULL, NULL, NULL, NULL) ||
        children != 1 || RegEnumKeyExW(key, 0, name, &n, NULL, NULL, NULL, stamp) ||
        n != 9 || name[0] != 'T' || name[8] != 'Y' || name[9])
        return 224;
    if (RegCreateKeyExW(key, L"Temporary\\Child", 0, NULL, 0, 3, NULL, &sub, &disposition) ||
        disposition != 2 || RegDeleteValueW(sub, L"Number") || RegCloseKey(sub) || RegCloseKey(key))
        return 225;
    return 0;
}

static int test_inventory(void) {
    // HKEY_USERS has no backing directory on a fresh setup. Both the
    // predefined handle and an explicitly opened root must be enumerable.
    TestKey users = (TestKey)(int32_t)0x80000003u, opened;
    unsigned count = ~0u, again = ~0u;
    if (RegQueryInfoKeyW(users, NULL, NULL, NULL, &count, NULL, NULL, NULL, NULL, NULL, NULL, NULL) ||
        count == ~0u || RegOpenKeyExW(users, NULL, 0, 0x20019u, &opened) ||
        RegQueryInfoKeyW(opened, NULL, NULL, NULL, &again, NULL, NULL, NULL, NULL, NULL, NULL, NULL) ||
        count != again || RegCloseKey(opened))
        return 139;
    if (!count) {
        uint16_t name[2];
        unsigned capacity = 2;
        if (RegEnumKeyExW(users, 0, name, &capacity, NULL, NULL, NULL, NULL) != 259)
            return 139;
    }
    int temporary = test_temporary_keys();
    if (temporary)
        return temporary;
    int classes = test_class_names();
    if (classes)
        return classes;
    const uint16_t *path = sizeof(TestKey) == 4 ? L"Software\\WXE Test\\Inventory32"
                                               : L"Software\\WXE Test\\Inventory64";
    static const uint16_t name[] = {0xd83d, 0xde00, '.', 'x', 'y', 'z', 0};
    TestKey user = (TestKey)(int32_t)0x80000001u;
    TestKey key, sub;
    unsigned n = 1, children = 0, longest = 0, max_class = 9, values = 0, max_name = 0, max_data = 0;
    unsigned time[2] = {UINT32_MAX, UINT32_MAX};
    uint16_t cls[] = {42, 43};
    if (RegCreateKeyExW(user, path, 0, NULL, 0, 15, NULL, &key, NULL) ||
        RegCreateKeyExW(key, L"sub.key", 0, NULL, 0, 1, NULL, &sub, NULL) || RegCloseKey(sub) ||
        RegSetValueExW(key, NULL, 0, 3, NULL, 0) ||
        RegSetValueExW(key, name, 0, 1, L"anyOS", 12))
        return 129;
    uint16_t multi[5];
    unsigned bytes_multi = sizeof(multi), type_multi = 0;
    if (RegSetValueExA(key, "List", 0, 7, "a\0b\0", 5) ||
        RegGetValueW(key, NULL, L"List", 0, &type_multi, multi, &bytes_multi) ||
        type_multi != 7 || bytes_multi != 10 || multi[0] != 'a' || multi[1] ||
        multi[2] != 'b' || multi[3] || multi[4] || RegDeleteValueW(key, L"List") ||
        RegSetValueExA(key, NULL, 0, 3, NULL, 1) != 87)
        return 137;
    char ansi_class[2] = {42, 43};
    unsigned ansi_size = 1, ansi_values = 0;
    if (RegQueryInfoKeyA(key, ansi_class, &ansi_size, NULL, NULL, NULL, NULL,
                         &ansi_values, NULL, NULL, NULL, NULL) ||
        ansi_class[0] || ansi_class[1] != 43 || ansi_size || ansi_values != 2 ||
        RegQueryInfoKeyA(key, ansi_class, &ansi_size, NULL, NULL, NULL, NULL,
                         NULL, NULL, NULL, NULL, NULL) != 234)
        return 138;
    unsigned created = 0;
    if (RegCreateKeyExA(key, "sub.key", 0, NULL, 0, 1, NULL, &sub, &created) ||
        created != 2 || RegCloseKey(sub) ||
        RegCreateKeyExA(key, "invalid", 1, NULL, 0, 1, NULL, &sub, NULL) != 87)
        return 136;
    if (RegQueryInfoKeyW(key, cls, &n, NULL, &children, &longest, &max_class,
                         &values, &max_name, &max_data, NULL, time) ||
        n || cls[0] || cls[1] != 43 || children != 1 || longest != 7 || max_class ||
        values != 2 || max_name != 6 || max_data != 12 || time[1] == UINT32_MAX)
        return 130;
    int enumerated = test_enumeration(key);
    if (enumerated)
        return enumerated;
    cls[0] = 45;
    if (RegQueryInfoKeyW(key, cls, &n, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL) != 234 ||
        cls[0] != 45 || n ||
        RegQueryInfoKeyW(key, cls, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL) != 87 ||
        RegQueryInfoKeyW(key, NULL, NULL, &n, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL) != 87 ||
        RegQueryInfoKeyW(key, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, &n, NULL) || n)
        return 131;
    if (RegDeleteValueW(key, name) ||
        RegQueryInfoKeyW(key, NULL, NULL, NULL, NULL, NULL, NULL, &values, &max_name, &max_data, NULL, NULL) ||
        values != 1 || max_name || max_data || RegDeleteValueW(key, NULL) || RegCloseKey(key) ||
        RegQueryInfoKeyW(key, NULL, NULL, NULL, NULL, NULL, NULL, &values, NULL, NULL, NULL, NULL) != 6)
        return 132;
    if (RegOpenKeyExW(user, path, 0, 2, &key) ||
        RegEnumKeyExW(key, 0, cls, &n, NULL, NULL, NULL, NULL) != 5 ||
        RegEnumKeyW(key, 0, cls, n) != 5 || RegEnumKeyA(key, 0, ansi_class, 2) != 5 ||
        RegEnumValueW(key, 0, cls, &n, NULL, NULL, NULL, NULL) != 5 ||
        RegQueryInfoKeyW(key, NULL, NULL, NULL, NULL, NULL, NULL, &values, NULL, NULL, NULL, NULL) != 5 ||
        RegCloseKey(key))
        return 133;
    TestKey machine = (TestKey)(int32_t)0x80000002u;
    if (RegOpenKeyExA(machine, "Software\\Microsoft\\Windows NT\\CurrentVersion", 0, 1, &key) ||
        RegCloseKey(key) ||
        RegOpenKeyA(user, "Software\\Classes\\WXEProbe.Unregistered", &key) != 2 ||
        RegOpenKeyExA(user, "Software\\Classes\\WXEProbe.Unregistered", 0, 1, &key) != 2)
        return 135;
    uint16_t builtin[32];
    n = 32;
    if (RegOpenKeyExW(machine, L"Software\\Microsoft\\Windows NT\\CurrentVersion", 0, 1, &key) ||
        RegQueryInfoKeyW(key, NULL, NULL, NULL, &children, NULL, NULL, &values,
                         &max_name, &max_data, NULL, NULL) ||
        children || values != 4 || max_name != 25 || max_data < 4 ||
        RegEnumValueW(key, 0, builtin, &n, NULL, NULL, NULL, NULL) || n != 25 ||
        RegEnumValueW(key, 4, builtin, &n, NULL, NULL, NULL, NULL) != 259 || RegCloseKey(key))
        return 134;
    return 0;
}
