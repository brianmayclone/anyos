// SPDX-License-Identifier: MIT
// Registry helpers of shlwapi. They open the key for each call, expand
// REG_EXPAND_SZ and end strings with a terminator like RegGetValue.
enum { ANY_KIND = 0xffff };
long API(SHQueryValueExW, 24) SHQueryValueExW(Handle key, const Unit *name, unsigned *reserved, unsigned *type,
                                              void *data, unsigned *bytes) {
    return reserved ? INVALID : RegGetValueW(key, NULL, name, ANY_KIND, type, data, bytes);
}
long API(SHQueryValueExA, 24) SHQueryValueExA(Handle key, const char *name, unsigned *reserved, unsigned *type,
                                              void *data, unsigned *bytes) {
    return reserved ? INVALID : RegGetValueA(key, NULL, name, ANY_KIND, type, data, bytes);
}
long API(SHGetValueW, 24) SHGetValueW(Handle key, const Unit *path, const Unit *name, unsigned *type, void *data,
                                      unsigned *bytes) {
    return RegGetValueW(key, path, name, ANY_KIND, type, data, bytes);
}
long API(SHGetValueA, 24) SHGetValueA(Handle key, const char *path, const char *name, unsigned *type, void *data,
                                      unsigned *bytes) {
    return RegGetValueA(key, path, name, ANY_KIND, type, data, bytes);
}
long API(SHSetValueW, 24) SHSetValueW(Handle key, const Unit *path, const Unit *name, unsigned type, const void *data,
                                      unsigned bytes) {
    Handle opened = key;
    long err = path && *path ? RegCreateKeyExW(key, path, 0, NULL, 0, ACCESS_SET, NULL, &opened, NULL) : 0;
    if (err)
        return err;
    err = RegSetValueExW(opened, name, 0, type, data, bytes);
    if (opened != key)
        RegCloseKey(opened);
    return err;
}
long API(SHSetValueA, 24) SHSetValueA(Handle key, const char *path, const char *name, unsigned type, const void *data,
                                      unsigned bytes) {
    Handle opened = key;
    long err = path && *path ? RegCreateKeyExA(key, path, 0, NULL, 0, ACCESS_SET, NULL, &opened, NULL) : 0;
    if (err)
        return err;
    err = RegSetValueExA(opened, name, 0, type, data, bytes);
    if (opened != key)
        RegCloseKey(opened);
    return err;
}
long API(SHDeleteValueW, 12) SHDeleteValueW(Handle key, const Unit *path, const Unit *name) {
    Handle opened;
    long err = RegOpenKeyExW(key, path, 0, ACCESS_SET, &opened);
    if (err)
        return err;
    err = RegDeleteValueW(opened, name);
    RegCloseKey(opened);
    return err;
}
long API(SHDeleteValueA, 12) SHDeleteValueA(Handle key, const char *path, const char *name) {
    Handle opened;
    long err = RegOpenKeyExA(key, path, 0, ACCESS_SET, &opened);
    if (err)
        return err;
    err = RegDeleteValueA(opened, name);
    RegCloseKey(opened);
    return err;
}
long API(SHDeleteKeyA, 8) SHDeleteKeyA(Handle key, const char *name) {
    Unit path[MAX_PATH_UNITS];
    return from_ansi(name, path) ? RegDeleteTreeW(key, name ? path : NULL) : TOO_LONG;
}
#ifdef _M_IX86
long API(SHDeleteKeyW, 8) SHDeleteKeyW(Handle key, const Unit *name) { return RegDeleteTreeW(key, name); }
#endif

// Look in the user hive before the machine hive. Keep the caller's type
// untouched when supplying default data, and retain the original capacity
// across both queries.
static long user_value(int wide, const void *path, const void *name, unsigned *type, void *data,
                       unsigned *bytes, int machine_only, const void *fallback, unsigned length) {
    if (!path || (data && !bytes) || (length && !fallback)) return INVALID;
    unsigned capacity = data ? *bytes : 0;
    unsigned actual = capacity, kind = 0;
    long err;
    for (unsigned root = machine_only ? MACHINE : USER; ; root = MACHINE) {
        actual = capacity;
        err = wide ? SHGetValueW(root, path, name, &kind, data, &actual)
                   : SHGetValueA(root, path, name, &kind, data, &actual);
        if (root == MACHINE || (err != MISSING && err != PATH_NOT_FOUND)) break;
    }
    if (err && length) {
        if (bytes) *bytes = length;
        if (data && length > capacity) return MORE;
        if (data) copy(data, fallback, length);
        return 0;
    }
    if (!err || err == MORE) {
        if (type) *type = kind;
        if (bytes) *bytes = actual;
    }
    return err;
}

long API(SHRegGetUSValueW, 32) SHRegGetUSValueW(const Unit *path, const Unit *name, unsigned *type,
    void *data, unsigned *bytes, int ignore_user, const void *fallback, unsigned length) {
    return user_value(1, path, name, type, data, bytes, ignore_user, fallback, length);
}
long API(SHRegGetUSValueA, 32) SHRegGetUSValueA(const char *path, const char *name, unsigned *type,
    void *data, unsigned *bytes, int ignore_user, const void *fallback, unsigned length) {
    return user_value(0, path, name, type, data, bytes, ignore_user, fallback, length);
}
