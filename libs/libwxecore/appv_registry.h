// SPDX-License-Identifier: MIT
// Per-process read-only overlay for packaged desktop language settings.
// No filesystem registry writes, activation data or machine policy imports.
#include "appv_language.h"
OS unsigned GetModuleFileNameW(Handle, Unit *, unsigned);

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

#include "appv_files.h"

// Expose only default LocalServer32 registrations naming the running EXE.
// These are read-only registry values. Never launch servers or import a
// package-supplied command line, arguments, or COM security settings.
static Unit server_paths[128][96], server_exe[260];
static unsigned server_count, server_bytes;
static void remember_server(LanguageHive *h, const uint8_t *key, void *context) {
    static const Unit classes[] = L"Software\\Classes\\";
    static const Unit token[] = L"[{AppVPackageRoot}]\\";
    const Unit *root = context;
    if (!server_bytes || server_count == 128 || !appv_prefix(h->path, classes)) return;
    const Unit *path = h->path + sizeof classes / 2 - 1;
    if (!appv_prefix(path, L"CLSID\\{")) return;
    for (unsigned i = 0; i < 36; i++) {
        Unit c = wxe_uppercase(path[7 + i]);
        if (i == 8 || i == 13 || i == 18 || i == 23) {
            if (c != '-') return;
        } else if (!(c >= '0' && c <= '9') && !(c >= 'A' && c <= 'F')) return;
    }
    if (!equal(path + 43, L"}\\LocalServer32")) return;
    unsigned prefix = 0;
    while (root[prefix]) prefix++;
    if (!appv_prefix(server_exe, root)) return;
    unsigned count = hive32(key + 36);
    if (!count || count > 64) return;
    const uint8_t *list = hive_cell(h, hive32(key + 40), count * 4);
    if (!list) return;
    for (unsigned i = 0; i < count; i++) {
        const uint8_t *v = hive_cell(h, hive32(list + 4 * i), 20);
        if (!v || hive16(v) != 0x6b76 || hive16(v + 2) || hive32(v + 12) != 1) continue;
        unsigned len = hive32(v + 4);
        Unit value[260];
        if (len <= sizeof token || len > sizeof value || (len & 1)) continue;
        const uint8_t *data = hive_cell(h, hive32(v + 8), len);
        if (!data) continue;
        for (unsigned j = 0; j < len / 2; j++) value[j] = hive16(data + 2 * j);
        if (value[len / 2 - 1] || !appv_prefix(value, token) ||
            !equal(value + sizeof token / 2 - 1, server_exe + prefix)) continue;
        Unit encoded[MAX_PATH_UNITS];
        unsigned n = 0;
        while (*path) {
            if (component(encoded, &n, &path, 0) || n >= 96) return;
            if (*path) ++path;
        }
        appv_copy(server_paths[server_count++], encoded, 2 * (n + 1));
        return;
    }
}

#define CLASSES 0x80000000u
static const Unit *class_path(const Key *key) {
    if (key->root == CLASSES) return key->path + ROOT_UNITS + 9;
    static const Unit prefix[] = L"\\KSOFTWARE\\KCLASSES";
    const Unit *path = key->path + ROOT_UNITS + 10;
    return match_prefix(path, prefix) ? path + sizeof prefix / 2 - 1 : NULL;
}
static int is_server(const Key *key) {
    const Unit *path = class_path(key);
    if (path)
        for (unsigned i = 0; i < server_count; i++)
            if (equal(server_paths[i], path)) return 1;
    return 0;
}

static int package_key(const Key *key) {
    if ((key->root != MACHINE && key->root != CLASSES) || key->view != VIEW_64 || key->temporary ||
        (key->access & (ACCESS_SET | ACCESS_CREATE)))
        return 0;
    // The WXE path begins with the disk root and a nine-character hive ID.
    const Unit *path = key->path + ROOT_UNITS + 10;
    if (key->root == MACHINE && !match_prefix(path, L"\\KSOFTWARE"))
        return 0;
    unsigned expected = 0;
    if (__atomic_compare_exchange_n(&language_state, &expected, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_ACQUIRE)) {
        Unit root[260];
        unsigned len = GetModuleFileNameW(0, server_exe, 260);
        if (len > 4 && len < 260 && equal(server_exe + len - 4, L".exe"))
            server_bytes = (len + 1) * 2;
        read_package_hives(remember_language, remember_server, root);
        __atomic_store_n(&language_state, 2, __ATOMIC_RELEASE);
    }
    if (__atomic_load_n(&language_state, __ATOMIC_ACQUIRE) != 2)
        return 0;
    unsigned n = 0;
    const Unit *cls = class_path(key);
    if (cls) {
        while (cls[n]) ++n;
        for (unsigned i = 0; i < server_count; i++) {
            Unit *p = server_paths[i];
            if (match_prefix(p, cls) && (!p[n] || p[n] == 92)) return 1;
        }
        return 0;
    }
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
    if (is_server(key)) {
        if (pick && !pick->directory && !pick->index) {
            pick->units = 0;
            pick->name[0] = 0;
            pick->found = 1;
        }
        add_value(inv, 0, server_bytes);
        return 0;
    }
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
