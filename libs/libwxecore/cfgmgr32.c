// SPDX-License-Identifier: MIT
// Read only the device inventory registered inside the WXE machine hive.
// A display surface alone does not register a Windows display driver.
#include <stddef.h>
#include <stdint.h>
typedef uint16_t Unit;
typedef uintptr_t Key;
typedef unsigned U;
long RegOpenKeyExW(Key, const Unit *, U, U, Key *);
long RegEnumKeyExW(Key, U, Unit *, U *, U *, Unit *, U *, U *);
long RegQueryValueExW(Key, const Unit *, U *, U *, void *, U *);
long RegCloseKey(Key);
Unit wxe_uppercase(Unit);
enum {
    POINTER = 3, FLAGS = 4, FAILURE = 19, SMALL = 26, DATA = 31,
    ENUMERATOR = 1, SERVICE = 2, PRESENT = 256, CLASS = 512,
    READ = 0x20019, MAX_ID = 200
};
typedef struct {
    Unit *out;
    const Unit *filter;
    U flags, cap, count, scanned;
    Unit id[MAX_ID];
} Inventory;

static int same(const Unit *a, const Unit *b) {
    for (U i = 0; i < MAX_ID; ++i) {
        if (wxe_uppercase(a[i]) != wxe_uppercase(b[i])) return 0;
        if (!a[i]) return 1;
    }
    return 0;
}

static U append_id(Inventory *inv, Key key, U len) {
    if (inv->flags & PRESENT) {
        // PnP's per-instance Control subkey is volatile. Offline device
        // registrations without a live control node must be excluded.
        Key control;
        if (RegOpenKeyExW(key, L"Control", 0, READ, &control)) return 0;
        RegCloseKey(control);
    }
    if (inv->flags & (CLASS | SERVICE)) {
        const Unit *name = inv->flags & CLASS ? L"ClassGUID" : L"Service";
        Unit value[MAX_ID];
        U type, bytes = sizeof value;
        if (RegQueryValueExW(key, name, NULL, &type, value, &bytes) || type != 1 ||
            bytes < 2 || bytes % 2 || bytes > sizeof value || value[bytes / 2 - 1] ||
            !same(value, inv->filter)) return 0;
    }
    if (inv->out) {
        if (inv->count + len + 2 > inv->cap) return SMALL;
        for (U i = 0; i <= len; ++i) inv->out[inv->count + i] = inv->id[i];
    }
    inv->count += len + 1;
    return 0;
}

// Exactly three components: enumerator, device and instance.
static U walk(Inventory *inv, Key key, U level, U start) {
    for (U i = 0;; ++i) {
        Unit name[256];
        U n = 256;
        long e = RegEnumKeyExW(key, i, name, &n, NULL, NULL, NULL, NULL);
        if (e == 259) return 0;
        if (e || ++inv->scanned > 16384) return FAILURE;
        if (!n || start + n + (level < 2) >= MAX_ID) continue;
        if (!level && (inv->flags & ENUMERATOR) && !same(name, inv->filter)) continue;
        Key child;
        e = RegOpenKeyExW(key, name, 0, READ, &child);
        if (e == 2) continue;
        if (e) return FAILURE;
        // Device instance identifiers are in capitals, however the key is spelled.
        for (U j = 0; j < n; ++j) inv->id[start + j] = wxe_uppercase(name[j]);
        inv->id[start + n] = level < 2 ? '\\' : 0;
        U err = level < 2 ? walk(inv, child, level + 1, start + n + 1)
                          : append_id(inv, child, start + n);
        RegCloseKey(child);
        if (err) return err;
    }
}

static U enumerate(const Unit *filter, U flags, Unit *out, U *len) {
    U mode = flags & ~PRESENT;
    if (mode && mode != ENUMERATOR && mode != SERVICE && mode != CLASS) return FLAGS;
    if (!len || (mode && !filter)) return POINTER;
    if (mode && !*filter) return DATA;
    if (out && !*len) return SMALL;
    Inventory inv = {.out = out, .filter = filter, .flags = flags, .cap = out ? *len : 0};
    Key key;
    long e = RegOpenKeyExW(0x80000002u, L"SYSTEM\\CurrentControlSet\\Enum", 0, READ, &key);
    if (!e) {
        U err = walk(&inv, key, 0, 0);
        RegCloseKey(key);
        if (err) return err;
    } else if (e != 2 && e != 3) return FAILURE;
    if (out) out[inv.count] = 0;
    *len = inv.count + 1;
    return 0;
}

__declspec(dllexport) U CM_Get_Device_ID_List_SizeW(U *len, const Unit *filter, U flags) {
    return enumerate(filter, flags, NULL, len);
}
__declspec(dllexport) U CM_Get_Device_ID_ListW(const Unit *filter, Unit *out, U len, U flags) {
    return out ? enumerate(filter, flags, out, &len) : POINTER;
}
