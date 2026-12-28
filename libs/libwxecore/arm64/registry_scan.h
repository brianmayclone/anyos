// SPDX-License-Identifier: MIT
// Persistent searches use the kernel's paged STORE_KEYS / STORE_VALUES API.
static int begin_scan(const Key *key, int shadow, int kinds, FindData *data, Handle *search) {
    *search = (Handle)-1;
    if (shadow) return 0;
    *search = store_first(key->path, data, kinds);
    if (*search != (Handle)-1) return 0;
    unsigned err = GetLastError();
    return err == MISSING ? 0 : err ? (int)err : DENIED;
}
static int key_find_next(Handle h, FindData *data) {
    return store_next(store_searches[h - STORE_FIND_FIRST], data);
}
static int key_find_close(Handle h) {
    store_close(h - STORE_FIND_FIRST);
    return 1;
}
