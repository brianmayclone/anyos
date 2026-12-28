// SPDX-License-Identifier: MIT
static int inventory(const Key *key, Inventory *inv, Selection *pick) {
    return scan(key, inv, pick, 0);
}
static int append_value(Key *key, const Unit *name) {
    unsigned n = length(key->path);
    return component(key->path, &n, &name, 1);
}
static int key_unlink(const Unit *path) {
    StoreCall call = {.op = STORE_REMOVE};
    return store_call(&call, path) != ~0u;
}
#define key_rmdir key_unlink
static void changed(const Unit *path, unsigned change) {
    close_cursors(0, path, 0);
    if (change == 1) close_cursors(0, path, 1);
}
