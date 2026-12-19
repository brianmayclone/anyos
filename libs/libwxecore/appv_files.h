// SPDX-License-Identifier: MIT
// Bound discovery to the calling executable's own App-V package.
#pragma once
#include "appv_language.h"

static void appv_copy(Unit *dst, const Unit *src, unsigned bytes) {
    for (unsigned i = 0; i < bytes / 2; i++) dst[i] = src[i];
}

static int appv_prefix(const Unit *s, const Unit *prefix) {
    while (*prefix) {
        Unit a = *s++, b = *prefix++;
        if (a >= 'a' && a <= 'z') a -= 32;
        if (b >= 'a' && b <= 'z') b -= 32;
        if (a != b) return 0;
    }
    return 1;
}

static void read_package_hives(LanguageSink sink,
                               void (*visit)(LanguageHive *, const uint8_t *, void *),
                               Unit *root) {
    Unit path[260];
    unsigned n = GetModuleFileNameW(0, path, 260);
    static const Unit base[] = L"C:\\Program Files\\";
    unsigned pos = sizeof(base) / 2 - 1;
    if (!n || n >= 260 || !appv_prefix(path, base))
        return;
    while (path[pos] && path[pos] != '\\')
        ++pos;
    if (!appv_prefix(path + pos, L"\\root\\") || pos > 220)
        return;
    if (root) {
        for (unsigned i = 0; i < pos + 6; i++) root[i] = path[i];
        root[pos + 6] = 0;
    }
    appv_copy(path + pos, L"\\AppXManifest.xml", sizeof(L"\\AppXManifest.xml"));
    unsigned attr = GetFileAttributesW(path);
    if (attr == ~0u || (attr & (16 | 0x400)))
        return;
    appv_copy(path + pos, L"\\root\\vreg\\*.vreg.dat", sizeof(L"\\root\\vreg\\*.vreg.dat"));
    pos += sizeof(L"\\root\\vreg\\") / 2 - 1;
    struct {
        unsigned attributes, created[2], accessed[2], written[2], high, low, reserved[2];
        Unit name[260], alternate[14];
    } item;
    uintptr_t search = FindFirstFileW(path, &item);
    if (search == (uintptr_t)-1)
        return;
    unsigned budget = 32 * 1024 * 1024, limit = 128;
    do {
        unsigned size = item.low;
        if (item.high || size < 8192 || size > 4194304 || size > budget || (item.attributes & 0x410))
            continue;
        n = 0;
        while (pos + n < 259 && item.name[n] && item.name[n] != '\\' &&
               item.name[n] != '/' && item.name[n] != ':')
            ++n;
        if (item.name[n] || n < 10 || !appv_prefix(item.name + n - 9, L".vreg.dat"))
            continue;
        appv_copy(path + pos, item.name, 2 * (n + 1));
        budget -= size;
        uintptr_t f = CreateFileW(path, 0x80000000u, 7, NULL, 3, 0, 0);
        if (f == (uintptr_t)-1)
            continue;
        uint8_t *data = HeapAlloc(GetProcessHeap(), 0, size);
        if (data) {
            unsigned got;
            if (ReadFile(f, data, size, &got, NULL) && got == size)
                scan_appv_hive(data, size, sink, visit, root);
            HeapFree(GetProcessHeap(), 0, data);
        }
        CloseHandle(f);
    } while (--limit && budget && FindNextFileW(search, &item));
    FindClose(search);
}
