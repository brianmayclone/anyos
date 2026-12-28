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
extern unsigned GetCurrentProcessId(void);
extern Handle CreateFileW(const Unit *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
extern int ReadFile(Handle, void *, unsigned, unsigned *, void *);
extern int WriteFile(Handle, const void *, unsigned, unsigned *, void *);
extern int GetFileSizeEx(Handle, uint64_t *);
extern int CloseHandle(Handle);
extern int MoveFileExW(const Unit *, const Unit *, unsigned);
extern unsigned GetTempFileNameW(const Unit *, const Unit *, unsigned, Unit *);
