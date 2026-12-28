// SPDX-License-Identifier: MIT
// Persistent searches use the kernel's paged STORE_KEYS / STORE_VALUES API.
extern Handle FindFirstFileW(const Unit *, void *);
extern int FindNextFileW(Handle, void *);
extern int FindClose(Handle);
static int begin_scan(const Key *key, int shadow, int kinds, FindData *data, Handle *search) {
    *search = (Handle)-1;
    if (shadow || key->temporary) {
        Unit pattern[MAX_PATH_UNITS];
        unsigned n = length(key->path);
        copy(pattern, key->path, (n + 1) * sizeof(Unit));
        if (shadow) {
            copy(pattern, ram_root, ROOT_UNITS * sizeof(Unit));
            if (!is_directory(pattern)) return 0;
        }
        if (append(pattern, &n, 92) || append(pattern, &n, '*')) return TOO_LONG;
        *search = FindFirstFileW(pattern, data);
    } else *search = store_first(key->path, data, kinds);
    if (*search != (Handle)-1) return 0;
    unsigned err = GetLastError();
    return err == MISSING ? 0 : err ? (int)err : DENIED;
}
static int key_find_next(Handle h, FindData *data) {
    if (h - STORE_FIND_FIRST >= STORE_FINDS) return FindNextFileW(h, data);
    return store_next(store_searches[h - STORE_FIND_FIRST], data);
}
static int key_find_close(Handle h) {
    if (h - STORE_FIND_FIRST >= STORE_FINDS) return FindClose(h);
    store_close(h - STORE_FIND_FIRST);
    return 1;
}
