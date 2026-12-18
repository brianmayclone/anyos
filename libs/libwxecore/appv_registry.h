// SPDX-License-Identifier: MIT
// Per-process read-only overlay for packaged desktop language settings.
// No filesystem registry writes, activation data or machine policy imports.
#include "appv_language.h"
OS unsigned GetModuleFileNameW(Handle, Unit *, unsigned);
OS Handle GetProcessHeap(void);
OS void *HeapAlloc(Handle, unsigned, size_t);
OS int HeapFree(Handle, unsigned, void *);

typedef struct {
    Unit path[MAX_PATH_UNITS], name[64];
    unsigned value, units;
} PackageValue;
static PackageValue language_values[64];
static unsigned language_count, language_state;

static void remember_language(const Unit *key, const Unit *name, unsigned value) {
    if (language_count >= 64)
        return;
    PackageValue *v = language_values + language_count;
    unsigned n = 0;
    while (*key) {
        if (component(v->path, &n, &key, 0))
            return;
        if (*key)
            ++key;
    }
    for (unsigned i = 0; i < language_count; ++i)
        if (equal(language_values[i].path, v->path) && equal(language_values[i].name, name))
            return;
    for (n = 0; name[n]; ++n)
        v->name[n] = name[n];
    v->name[n] = 0;
    v->units = n;
    v->value = value;
    ++language_count;
}

static int match_prefix(const Unit *path, const Unit *prefix) {
    while (*prefix)
        if (wxe_uppercase(*path++) != wxe_uppercase(*prefix++))
            return 0;
    return 1;
}

static void read_package_languages(void) {
    Unit path[260];
    unsigned n = GetModuleFileNameW(0, path, 260);
    static const Unit base[] = L"C:\\Program Files\\";
    unsigned pos = sizeof(base) / 2 - 1;
    if (!n || n >= 260 || !match_prefix(path, base))
        return;
    while (path[pos] && path[pos] != '\\')
        ++pos;
    if (!match_prefix(path + pos, L"\\root\\") || pos > 220)
        return;
    copy(path + pos, L"\\AppXManifest.xml", sizeof(L"\\AppXManifest.xml"));
    unsigned attr = GetFileAttributesW(path);
    if (attr == ~0u || (attr & (16 | 0x400)))
        return;
    copy(path + pos, L"\\root\\vreg\\*.vreg.dat", sizeof(L"\\root\\vreg\\*.vreg.dat"));
    pos += sizeof(L"\\root\\vreg\\") / 2 - 1;
    FindData item;
    Handle search = FindFirstFileW(path, &item);
    if (search == (Handle)-1)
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
        if (item.name[n] || n < 10 || !equal(item.name + n - 9, L".vreg.dat"))
            continue;
        copy(path + pos, item.name, 2 * (n + 1));
        budget -= size;
        Handle f = CreateFileW(path, 0x80000000u, 7, NULL, 3, 0, 0);
        if (f == (Handle)-1)
            continue;
        uint8_t *data = HeapAlloc(GetProcessHeap(), 0, size);
        if (data) {
            unsigned got;
            if (ReadFile(f, data, size, &got, NULL) && got == size)
                scan_language_hive(data, size, remember_language);
            HeapFree(GetProcessHeap(), 0, data);
        }
        CloseHandle(f);
    } while (--limit && budget && FindNextFileW(search, &item));
    FindClose(search);
}

static int package_key(const Key *key) {
    if (key->root != MACHINE || key->view != VIEW_64 || key->temporary ||
        (key->access & (ACCESS_SET | ACCESS_CREATE)))
        return 0;
    // The WXE path begins with the disk root and a nine-character hive ID.
    const Unit *path = key->path + ROOT_UNITS + 10;
    if (!match_prefix(path, L"\\KSOFTWARE"))
        return 0;
    unsigned expected = 0;
    if (__atomic_compare_exchange_n(&language_state, &expected, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_ACQUIRE)) {
        read_package_languages();
        __atomic_store_n(&language_state, 2, __ATOMIC_RELEASE);
    }
    if (__atomic_load_n(&language_state, __ATOMIC_ACQUIRE) != 2)
        return 0;
    unsigned n = 0;
    while (path[n])
        ++n;
    for (unsigned i = 0; i < language_count; ++i) {
        Unit *p = language_values[i].path;
        if (match_prefix(p, path) && (!p[n] || p[n] == '\\'))
            return 1;
    }
    return 0;
}

static int package_inventory(const Key *key, Inventory *inv, Selection *pick) {
    const Unit *path = key->path + ROOT_UNITS + 10;
    for (unsigned i = 0; i < language_count; ++i) {
        const PackageValue *v = language_values + i;
        if (!equal(v->path, path))
            continue;
        if (pick && !pick->directory && pick->index == inv->values) {
            pick->units = v->units;
            copy(pick->name, v->name, (v->units + 1) * 2);
            pick->found = 1;
        }
        add_value(inv, v->units, 4);
    }
    return 0;
}
