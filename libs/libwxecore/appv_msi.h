// SPDX-License-Identifier: MIT
// Package-private Win64 Installer registrations. Never publish these in
// the shared installer index or infer a registration from a file name.
IMPORT unsigned GetModuleFileNameW(uintptr_t, Unit *, unsigned);
IMPORT uintptr_t FindFirstFileW(const Unit *, void *);
IMPORT int FindNextFileW(uintptr_t, void *);
IMPORT int FindClose(uintptr_t);
#include "appv_files.h"

static struct Index package_index;
static unsigned package_state, package_units;

static int unpack_guid(Unit out[39], const Unit *packed) {
    // Installer reverses the first three fields and swaps each subsequent
    // pair of hexadecimal digits. Require exactly 32 digits.
    static const unsigned field_lengths[] = {8, 4, 4, 4, 12};
    unsigned pos = 0;
    out[pos++] = '{';
    for (unsigned field = 0; field < 5; field++) {
        unsigned n = field_lengths[field];
        if (field) out[pos++] = '-';
        for (unsigned i = 0; i < n; i++)
            out[pos++] = upper(packed[field < 3 ? n - 1 - i : (i ^ 1)]);
        packed += n;
    }
    out[37] = '}';
    out[38] = 0;
    return guid(out);
}

struct PackageFeature {
    const Unit *product, *name, *members;
    unsigned count;
};
static struct PackageFeature package_features[1024];
static unsigned feature_count;

// UserData's machine feature values list components as groups of twenty
// Installer base-85 digits. Four little-endian DWORDs produce the packed
// GUID used by the Components keys. Reject truncated or overflowing words.
static int feature_guid(Unit guid[39], const Unit *member) {
    static const char digits[] =
        "!$%&'()*+,-.0123456789=?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[]^_`abcdefghijklmnopqrstuvwxyz{}~";
    Unit packed[32];
    for (unsigned word = 0; word < 4; word++) {
        unsigned value = 0;
        for (int i = 4; i >= 0; i--) {
            unsigned d = 0;
            while (digits[d] && digits[d] != member[5 * word + i]) d++;
            if (!digits[d] || value > (UINT32_MAX - d) / 85) return 0;
            value = value * 85 + d;
        }
        for (unsigned i = 0; i < 8; i++, value >>= 4)
            packed[word * 8 + i] = "0123456789ABCDEF"[value & 15];
    }
    return unpack_guid(guid, packed);
}

static void package_feature(LanguageHive *h, const uint8_t *key) {
    static const Unit prefix[] =
        L"Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\UserData\\S-1-5-18\\Products\\";
    if (!appv_prefix(h->path, prefix)) return;
    const Unit *packed = h->path + sizeof prefix / 2 - 1;
    Unit product[39];
    unsigned n = 0;
    while (packed[n] && packed[n] != '\\') n++;
    if (n != 32 || compare(packed + n, L"\\Features") || !unpack_guid(product, packed)) return;
    unsigned count = hive32(key + 36);
    if (!count || count > 1024) return;
    const uint8_t *list = hive_cell(h, hive32(key + 40), count * 4);
    if (!list) return;
    for (unsigned i = 0; i < count && feature_count < 1024; i++) {
        unsigned off = hive32(list + 4 * i);
        const uint8_t *v = hive_cell(h, off, 20);
        if (!v || hive16(v) != 0x6b76 || hive32(v + 12) != 1) continue;
        unsigned bytes = hive16(v + 2), len = hive32(v + 4);
        if (!hive_cell(h, off, 20 + bytes) || len < 42 || len > 40962 || len % 40 != 2)
            continue;
        Unit name[39];
        n = hive_name(v + 20, bytes, hive16(v + 16) & 1, name, 39);
        const uint8_t *data = hive_cell(h, hive32(v + 8), len);
        if (!n || !data || hive16(data + len - 2) ||
            package_units + 40 + n + len / 2 > LIMIT / 2) continue;
        if (!package_index.text) {
            package_index.text = HeapAlloc(GetProcessHeap(), 0, LIMIT);
            if (!package_index.text) return;
        }
        Unit *record = package_index.text + package_units;
        appv_copy(record, product, sizeof product);
        appv_copy(record + 39, name, 2 * (n + 1));
        Unit *members = record + 40 + n;
        for (unsigned j = 0; j < len / 2; j++) members[j] = hive16(data + j * 2);
        package_features[feature_count++] = (struct PackageFeature){record, record + 39, members, len / 40};
        package_units += 40 + n + len / 2;
    }
}

static int package_feature_state(const Unit *product, const Unit *feature) {
    if (__atomic_load_n(&package_state, __ATOMIC_ACQUIRE) != 2) return STATE_UNKNOWN;
    for (unsigned i = 0; i < feature_count; i++) {
        const struct PackageFeature *f = &package_features[i];
        if (compare(f->product, product) || compare(f->name, feature)) continue;
        int state = STATE_UNKNOWN;
        for (unsigned j = 0; j < f->count; j++) {
            Unit component[39];
            if (!feature_guid(component, f->members + 20 * j)) return STATE_BAD_CONFIG;
            for (unsigned k = 0; k < package_index.count; k++) {
                const struct Row *row = &package_index.rows[k];
                if (compare(row->component, component) || compare(row->product, product)) continue;
                unsigned attr = GetFileAttributesW(row->key);
                if (attr == UINT32_MAX || (attr & 0x410)) return STATE_ABSENT;
                state = STATE_LOCAL;
                break;
            }
        }
        return state;
    }
    return STATE_UNKNOWN;
}

static void package_component(LanguageHive *h, const uint8_t *key, void *root) {
    static const Unit prefix[] =
        L"Software\\Microsoft\\Windows\\CurrentVersion\\Installer\\UserData\\S-1-5-18\\Components\\";
    if (!appv_prefix(h->path, prefix)) { package_feature(h, key); return; }
    const Unit *packed = h->path + sizeof prefix / 2 - 1;
    Unit component[39];
    unsigned n = 0;
    while (packed[n]) n++;
    if (n != 32 || !unpack_guid(component, packed)) return;
    unsigned count = hive32(key + 36);
    if (!count || count > 256) return;
    const uint8_t *list = hive_cell(h, hive32(key + 40), count * 4);
    if (!list) return;
    for (unsigned i = 0; i < count && package_index.count < 4096; i++) {
        uint32_t off = hive32(list + 4 * i);
        const uint8_t *v = hive_cell(h, off, 20);
        if (!v || hive16(v) != 0x6b76 || hive32(v + 12) != 1) continue;
        unsigned bytes = hive16(v + 2), length = hive32(v + 4);
        Unit name[33], product[39], value[260], file[260];
        if (!hive_cell(h, off, 20 + bytes) ||
            hive_name(v + 20, bytes, hive16(v + 16) & 1, name, 33) != 32 ||
            !unpack_guid(product, name) || length < 4 || length > sizeof value || (length & 1))
            continue;
        const uint8_t *data = hive_cell(h, hive32(v + 8), length);
        if (!data) continue;
        unsigned j = 0;
        for (; j < length / 2; j++) {
            value[j] = hive16(data + 2 * j);
            if (!value[j]) break;
        }
        if (j != length / 2 - 1 || j < 4 ||
            (compare(value + j - 4, L".dll") && compare(value + j - 4, L".exe"))) continue;
        static const Unit app[] = L"[{AppVPackageRoot}]\\";
        static const Unit common[] = L"[{ProgramFilesCommonX64}]\\";
        const Unit *suffix, *directory;
        if (appv_prefix(value, app)) {
            suffix = value + sizeof app / 2 - 1;
            directory = L"";
        } else if (appv_prefix(value, common)) {
            suffix = value + sizeof common / 2 - 1;
            directory = L"vfs\\ProgramFilesCommonX64\\";
        } else continue;
        const Unit *parts[] = {root, directory, suffix};
        n = 0;
        for (unsigned k = 0; k < 3; k++)
            for (const Unit *p = parts[k]; *p && n < 260; p++) file[n++] = *p;
        if (n >= 260 || package_units + 79 + n > LIMIT / 2) continue;
        file[n] = 0;
        if (!key_path(file)) continue;
        if (!package_index.text) {
            package_index.text = HeapAlloc(GetProcessHeap(), 0, LIMIT);
            if (!package_index.text) return;
        }
        if (!package_index.rows) {
            package_index.rows = HeapAlloc(GetProcessHeap(), 0, 4096 * sizeof(struct Row));
            if (!package_index.rows) return;
        }
        Unit *record = package_index.text + package_units;
        appv_copy(record, product, sizeof product);
        appv_copy(record + 39, component, sizeof component);
        appv_copy(record + 78, file, (n + 1) * 2);
        package_units += 79 + n;
        unsigned slot = package_index.count++;
        struct Row *row = package_index.rows;
        while (slot && compare(row[slot - 1].product, product) > 0) {
            row[slot] = row[slot - 1];
            slot--;
        }
        row[slot].product = record;
        row[slot].component = record + 39;
        row[slot].key = record + 78;
        row[slot].group = row[slot].qualifier = row[slot].data = row[slot].upgrade = L"";
    }
}

static void load_package_components(struct Index *index) {
    unsigned expected = 0;
    if (__atomic_compare_exchange_n(&package_state, &expected, 1, 0,
                                    __ATOMIC_ACQUIRE, __ATOMIC_ACQUIRE)) {
        Unit root[260];
        read_package_hives(NULL, package_component, root);
        __atomic_store_n(&package_state, 2, __ATOMIC_RELEASE);
    }
    if (__atomic_load_n(&package_state, __ATOMIC_ACQUIRE) == 2) {
        *index = package_index;
        index->borrowed = 1;
    }
}
