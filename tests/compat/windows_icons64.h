// SPDX-License-Identifier: MIT
// Resolve by name like a Win64 delay-load import. All IMAGE resources live
// above 4 GiB, including the PNG data and group directory.
#pragma once
static int test_icons64(void) {
    uintptr_t module = GetModuleHandleA(0), user = LoadLibraryA("user32.dll");
    uintptr_t (*icon)(uintptr_t, const uint16_t *) = GetProcAddress(user, "LoadIconW");
    uintptr_t (*ansi)(uintptr_t, const char *) = GetProcAddress(user, "LoadIconA");
    uintptr_t (*image)(uintptr_t, const uint16_t *, unsigned, int, int, unsigned) =
        GetProcAddress(user, "LoadImageW");
    uintptr_t (*copy)(uintptr_t) = GetProcAddress(user, "CopyIcon");
    int (*destroy)(uintptr_t) = GetProcAddress(user, "DestroyIcon");
    uintptr_t (*cursor)(uintptr_t, const uint16_t *) = GetProcAddress(user, "LoadCursorW");
    uintptr_t (*get_cursor)(void) = GetProcAddress(user, "GetCursor");
    uintptr_t (*set_cursor)(uintptr_t) = GetProcAddress(user, "SetCursor");
    if (module <= UINT32_MAX || !user || !icon || !ansi || !image || !copy || !destroy ||
        !cursor || !get_cursor || !set_cursor)
        return 1;
    uintptr_t png = icon(module, (const uint16_t *)101);
    uintptr_t dib = icon(module, L"APPICON");
    if (!png || !dib || png == dib || icon(module, (const uint16_t *)101) != png ||
        ansi(module, "APPICON") != dib || !destroy(dib) || icon(module, L"APPICON") != dib)
        return 2;
    if (icon(module, L"MISSING") || GetLastError() != 1814 ||
        icon(module, (const uint16_t *)303) || GetLastError() != 13 ||
        icon(module, (const uint16_t *)304) || GetLastError() != 13 ||
        image(module, L"APPICON", 1, -1, 1, 0) || GetLastError() != 87)
        return 3;
    uintptr_t own = image(module, L"PNGICON", 1, 48, 48, 0);
    uintptr_t duplicate = copy(own);
    if (!own || !duplicate || duplicate == own || copy(own | (1ull << 32)) ||
        destroy(own | (1ull << 32)) || !destroy(own) || copy(own) ||
        !destroy(duplicate) || destroy(duplicate) || GetLastError() != 1402)
        return 4;
    uintptr_t arrow = cursor(0, (const uint16_t *)32512);
    if (!arrow || get_cursor() != arrow || cursor(0, (const uint16_t *)0x100007f00ull) ||
        GetLastError() != 1814 || set_cursor(dib) || GetLastError() != 1403 || get_cursor() != arrow)
        return 5;
    return 0;
}
