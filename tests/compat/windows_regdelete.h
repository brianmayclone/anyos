// SPDX-License-Identifier: MIT
// Limit destructive tests to a new subkey owned by this disposable probe.
#pragma once
#define DELAPI __declspec(dllimport) long __stdcall
DELAPI RegDeleteTreeW(uintptr_t, const uint16_t *);
DELAPI RegDeleteKeyA(uintptr_t, const char *);
DELAPI RegDeleteKeyW(uintptr_t, const uint16_t *);
DELAPI RegDeleteKeyExW(uintptr_t, const uint16_t *, unsigned, unsigned);
#undef DELAPI

static int test_registry_delete(void) {
    uintptr_t user = (uintptr_t)(int32_t)0x80000001u, base, sub, read_only;
    const uint16_t *path = L"Software\\WXE Test\\DeleteProbe";
    unsigned disposition = 0, number = 1234;
    if (RegCreateKeyExW(user, path, 0, NULL, 0, 0x1000f, NULL, &base, &disposition) ||
        disposition != 1)
        return 209;
    if (RegCreateKeyExW(base, L"Tree\\Disk", 0, NULL, 0, 3, NULL, &sub, NULL) ||
        RegSetValueExW(sub, L"Tag", 0, 4, &number, 4) || RegCloseKey(sub) ||
        RegCreateKeyExW(base, L"Tree\\Ram\\Leaf", 0, NULL, 1, 3, NULL, &sub, NULL) ||
        RegSetValueExW(sub, NULL, 0, 4, &number, 4) || RegCloseKey(sub) ||
        RegCreateKeyExW(base, L"Sibling", 0, NULL, 0, 3, NULL, &sub, NULL) ||
        RegSetValueExW(sub, NULL, 0, 4, &number, 4) || RegCloseKey(sub))
        return 210;
    if (RegOpenKeyExW(user, path, 0, 1, &read_only) ||
        RegDeleteTreeW(read_only, L"Tree") != 5 || RegCloseKey(read_only) ||
        RegDeleteKeyA(base, "Tree") != 5 || RegDeleteKeyA(base, "Tree\\Disk") ||
        RegDeleteKeyW(base, L"Tree") != 5 || RegDeleteKeyExW(base, L"Tree", 0x300, 0) != 87 ||
        RegDeleteTreeW(user, NULL) != 5 || RegDeleteTreeW(base, L"Tree"))
        return 211;
    if (RegOpenKeyExW(base, L"Tree", 0, 1, &sub) != 2 || RegDeleteKeyW(base, L"Tree") != 2 ||
        RegDeleteKeyExW(base, L"Sibling", 0, 0) ||
        RegSetValueExW(base, L"Number", 0, 4, &number, 4) ||
        RegDeleteTreeW(base, NULL) || RegCloseKey(base) ||
        RegDeleteKeyW(user, path) || RegOpenKeyExW(user, path, 0, 1, &base) != 2)
        return 212;
    return 0;
}
