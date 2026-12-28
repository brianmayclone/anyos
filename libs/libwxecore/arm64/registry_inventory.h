// SPDX-License-Identifier: MIT
static int inventory(const Key *key, Inventory *inv, Selection *pick) {
    int err = scan(key, inv, pick, 0);
    if (err || key->temporary || (pick && (pick->found || !pick->directory))) return err;
    return scan(key, inv, pick, 1);
}
static int append_value(Key *key, const Unit *name) {
    unsigned n = length(key->path);
    return component(key->path, &n, &name, 1);
}
static int key_unlink(const Unit *path) {
    if (!in_store(path)) return DeleteFileW(path);
    StoreCall call = {.op = STORE_REMOVE};
    return store_call(&call, path) != ~0u;
}
static void changed(const Unit *path, unsigned change) {
    close_cursors(0, path, 0);
    if (change == 1) close_cursors(0, path, 1);
}
