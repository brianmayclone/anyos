// SPDX-License-Identifier: MIT
// RegGetValue guarantees terminated strings even for counted, unterminated writes.
#pragma once
static int test_registry_strings(void) {
    uintptr_t user = (uintptr_t)(int32_t)0x80000001u, key;
    unsigned bytes = 0, type = 0;
    uint16_t text[5] = {1, 2, 3, 4, 5};
    if (RegCreateKeyExW(user, L"Software\\WXE Test\\StringProbe", 0, NULL, 0, 3, NULL, &key, NULL))
        return 181;
    if (RegSetValueExW(key, L"String", 0, 1, L"ab", 4) ||
        RegGetValueW(key, NULL, L"String", 2, &type, NULL, &bytes) || type != 1 || bytes != 6)
        return 182;
    bytes = 4;
    if (RegGetValueW(key, NULL, L"String", 0x20000002, NULL, text, &bytes) != 234 ||
        bytes != 6 || text[0] || text[1] || text[2] != 3 ||
        RegGetValueW(key, NULL, L"String", 2, NULL, text, &bytes) ||
        text[0] != 'a' || text[1] != 'b' || text[2] || text[3] != 4)
        return 183;
    bytes = sizeof(text);
    if (RegSetValueExW(key, L"List", 0, 7, L"a\0b", 6) ||
        RegGetValueW(key, NULL, L"List", 32, &type, text, &bytes) ||
        type != 7 || bytes != 10 || text[0] != 'a' || text[1] || text[2] != 'b' || text[3] || text[4])
        return 184;
    text[0] = text[1] = 9;
    if (RegSetValueExW(key, L"List", 0, 7, NULL, 0) ||
        RegGetValueW(key, NULL, L"List", 32, &type, text, &bytes) ||
        bytes != 4 || text[0] || text[1])
        return 185;
    uint16_t path[16];
    bytes = sizeof(path);
    if (RegSetValueExW(key, L"Path", 0, 2, L"%SystemRoot%", 24) ||
        RegGetValueW(key, NULL, L"Path", 0x10000004, &type, path, &bytes) ||
        type != 2 || bytes != 26 || path[0] != '%' || path[11] != '%' || path[12])
        return 186;
    bytes = 0;
    if (RegGetValueW(key, NULL, L"Path", 2, &type, NULL, &bytes) ||
        type != 1 || bytes != 22 ||
        RegGetValueW(key, NULL, L"Path", 0, &type, path, &bytes) ||
        type != 1 || bytes != 22 || path[0] != 'C' || path[3] != 'W' || path[9] != 's' || path[10] ||
        RegCloseKey(key))
        return 187;
    return 0;
}
