// SPDX-License-Identifier: MIT
// Shared PE32/PE32+ probe of filesystem and built-in registry inventories.
#pragma once
#include <stddef.h>
#include <stdint.h>
typedef uintptr_t TestKey;
#define REGIMPORT __declspec(dllimport) long __stdcall
REGIMPORT RegOpenKeyExW(TestKey, const uint16_t *, unsigned, unsigned, TestKey *);
REGIMPORT RegCreateKeyExW(TestKey, const uint16_t *, unsigned, uint16_t *, unsigned,
                          unsigned, void *, TestKey *, unsigned *);
REGIMPORT RegSetValueExW(TestKey, const uint16_t *, unsigned, unsigned, const void *, unsigned);
REGIMPORT RegDeleteValueW(TestKey, const uint16_t *);
REGIMPORT RegCloseKey(TestKey);
REGIMPORT RegQueryInfoKeyW(TestKey, uint16_t *, unsigned *, unsigned *, unsigned *, unsigned *,
                           unsigned *, unsigned *, unsigned *, unsigned *, unsigned *, unsigned *);
REGIMPORT RegEnumValueW(TestKey, unsigned, uint16_t *, unsigned *, unsigned *, unsigned *, void *, unsigned *);
REGIMPORT RegEnumKeyExW(TestKey, unsigned, uint16_t *, unsigned *, unsigned *, uint16_t *, unsigned *, unsigned *);
#undef REGIMPORT

static int test_enumeration(TestKey key) {
    unsigned n = 8, cls = 1, written[2];
    uint16_t name[8], kind[1];
    if (RegEnumKeyExW(key, 0, name, &n, NULL, kind, &cls, written) ||
        n != 7 || cls || kind[0] || name[0] != 'S' || name[3] != '.' || name[7] ||
        RegEnumKeyExW(key, 1, name, &n, NULL, NULL, NULL, NULL) != 259)
        return 135;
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

static int test_inventory(void) {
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
        RegQueryInfoKeyW(key, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, &n, NULL) != 50)
        return 131;
    if (RegDeleteValueW(key, name) ||
        RegQueryInfoKeyW(key, NULL, NULL, NULL, NULL, NULL, NULL, &values, &max_name, &max_data, NULL, NULL) ||
        values != 1 || max_name || max_data || RegDeleteValueW(key, NULL) || RegCloseKey(key) ||
        RegQueryInfoKeyW(key, NULL, NULL, NULL, NULL, NULL, NULL, &values, NULL, NULL, NULL, NULL) != 6)
        return 132;
    if (RegOpenKeyExW(user, path, 0, 2, &key) ||
        RegEnumKeyExW(key, 0, cls, &n, NULL, NULL, NULL, NULL) != 5 ||
        RegEnumValueW(key, 0, cls, &n, NULL, NULL, NULL, NULL) != 5 ||
        RegQueryInfoKeyW(key, NULL, NULL, NULL, NULL, NULL, NULL, &values, NULL, NULL, NULL, NULL) != 5 ||
        RegCloseKey(key))
        return 133;
    TestKey machine = (TestKey)(int32_t)0x80000002u;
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
