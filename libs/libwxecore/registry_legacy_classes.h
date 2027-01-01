// SPDX-License-Identifier: MIT
// Older WXE releases stored both architectures in one HKCU branch.
// Only project a verified x86 in-process server into an absent 32-bit
// class. Do not copy records or change ownership of the old key.
OS int SetFilePointerEx(Handle, int64_t, int64_t *, unsigned);
#include "dll_image.h"

static int legacy_server(const Key *key, Unit path[MAX_PATH_UNITS], unsigned *bytes) {
    unsigned type;
    *bytes = MAX_PATH_UNITS * sizeof(Unit);
    if (query_physical(key, NULL, &type, path, bytes) || type != 1 ||
        *bytes < 10 || (*bytes & 1) || path[*bytes / 2 - 1] ||
        class_upper(path[0]) < 'A' || class_upper(path[0]) > 'Z' ||
        path[1] != ':' || path[2] != '\\') return 0;
    for (unsigned i = 3; i + 1 < *bytes / 2; ++i)
        if (!path[i] || path[i] == ':') return 0;
    Handle file = CreateFileW(path, 0x80000000u, 7, NULL, 3, 0, 0);
    if (file == (Handle)-1) return 0;
    int x86 = dll_image_matches(file, 0x014c, 0x10b);
    CloseHandle(file);
    return x86;
}

static int query_key(const Key *key, const Unit *name, unsigned *type, void *data, unsigned *bytes) {
    if (!key->legacy) return query_physical(key, name, type, data, bytes);
    if (name && *name && !equal(name, L"ThreadingModel")) return MISSING;
    Unit path[MAX_PATH_UNITS];
    unsigned size;
    if (!legacy_server(key, path, &size)) return MISSING;
    if (name && *name) return query_physical(key, name, type, data, bytes);
    unsigned cap = data ? *bytes : 0;
    if (type) *type = 1;
    if (bytes) *bytes = size;
    if (data && cap < size) return MORE;
    if (data) copy(data, path, size);
    return 0;
}

static int legacy_class_parent(const Unit *name, Unit *parent) {
    const Unit *start = name;
    for (const Unit *p = L"SOFTWARE\\CLASSES\\CLSID\\{"; *p; ++p)
        if (*p != class_upper(*name++)) return 0;
    for (unsigned i = 0; i < 36; ++i) {
        Unit c = class_upper(*name++);
        if (i == 8 || i == 13 || i == 18 || i == 23) {
            if (c != '-') return 0;
        } else if (!(c >= '0' && c <= '9') && !(c >= 'A' && c <= 'F')) return 0;
    }
    if (*name++ != '}' || !equal(name, L"\\InprocServer32")) return 0;
    unsigned n = name - start;
    copy(parent, start, n * sizeof(Unit));
    parent[n] = 0;
    return 1;
}

static int open_direct(Handle h, const Unit *name, unsigned access, int create,
                       Handle *out, unsigned *disp) {
    int err = open_physical(h, name, access, create, out, disp);
    if (!missing_key(err) || create || root_id(h) != USER || !name ||
        !(access & ACCESS_QUERY) || (access & ~(0x20019u | VIEW_32)) ||
        (!(access & VIEW_32) && sizeof(Handle) != 4)) return err;
    Unit path[MAX_PATH_UNITS];
    if (!legacy_class_parent(name, path)) return err;
    Handle native;
    int found = open_physical(USER, path, ACCESS_QUERY | VIEW_32, 0, &native, NULL);
    if (!found) RegCloseKey(native);
    if (!missing_key(found) ||
        open_physical(USER, name, ACCESS_QUERY | VIEW_64, 0, &native, NULL)) return err;
    Key key;
    int bad = lookup(native, &key);
    RegCloseKey(native);
    unsigned bytes;
    if (bad || key.package || key.temporary || !legacy_server(&key, path, &bytes)) return err;
    key.access = ACCESS_QUERY;
    key.view = VIEW_32;
    key.legacy = 1;
    return publish(&key, out);
}
