// SPDX-License-Identifier: MIT
// Shared key_component switches from the persistent root to the per-user
// RAM volume at the first volatile child. Never fall back to a disk key.
extern unsigned GetFileAttributesW(const Unit *);
extern int CreateDirectoryW(const Unit *, const void *);
extern int RemoveDirectoryW(const Unit *);
extern int DeleteFileW(const Unit *);
static void changed(const Unit *, unsigned);
static unsigned key_attributes(const Unit *path) {
    if (!in_store(path)) return GetFileAttributesW(path);
    StoreFound found;
    return store_find(path, &found) ? found.attributes : ~0u;
}
static int key_mkdir(const Unit *path) {
    if (!in_store(path)) return CreateDirectoryW(path, NULL);
    StoreCall call = {.op = STORE_MAKE};
    return store_call(&call, path) != ~0u;
}
static int key_rmdir(const Unit *path) {
    if (!in_store(path)) return RemoveDirectoryW(path);
    StoreCall call = {.op = STORE_REMOVE};
    return store_call(&call, path) != ~0u;
}
