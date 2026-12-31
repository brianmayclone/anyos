// SPDX-License-Identifier: MIT
// Removes registry keys and values that a package calls obsolete. Everything
// stays in memory until the transaction has ended, a failure puts it back.
#pragma once
IMPORT long RegEnumKeyExW(uintptr_t, unsigned, Unit *, unsigned *, unsigned *, Unit *, unsigned *, void *);
IMPORT long RegEnumValueW(uintptr_t, unsigned, Unit *, unsigned *, unsigned *, unsigned *, void *, unsigned *);
IMPORT long RegDeleteKeyExW(uintptr_t, const Unit *, unsigned, unsigned);
enum { CLEAR_TREE = 0x20, CLEAR_PATH = 512, CLEAR_NAME = 512, CLEAR_LIMIT = 16 * 1024 * 1024 };

// A key without kind, or one of its values. The newest comes first.
struct Cleared {
    struct Cleared *next;
    uintptr_t root;
    unsigned view, is_key, kind, size;
    Unit path[CLEAR_PATH], name[CLEAR_NAME];
    Byte data[];
};
struct Clearing {
    struct Cleared *first;
    unsigned used;
};

static struct Cleared *remember(struct Clearing *all, uintptr_t root, unsigned view, const Unit *path,
                                const Unit *name, unsigned size) {
    const unsigned bytes = sizeof(struct Cleared) + size;
    if (size > CLEAR_LIMIT || bytes > CLEAR_LIMIT - all->used)
        return NULL;
    struct Cleared *item = allocate(bytes);
    if (!item)
        return NULL;
    all->used += bytes;
    item->root = root;
    item->view = view;
    item->size = size;
    item->is_key = !name;
    item->kind = 0;
    // Both texts are shorter than their place, see the callers.
    unsigned i = 0;
    do item->path[i] = path[i]; while (path[i++]);
    i = 0;
    item->name[0] = 0;
    if (name)
        do item->name[i] = name[i]; while (name[i++]);
    return item;
}
static void remembered(struct Clearing *all, struct Cleared *item) {
    item->next = all->first;
    all->first = item;
}

static long clear_value(struct Clearing *all, uintptr_t root, unsigned view, const Unit *path, const Unit *name) {
    uintptr_t key;
    long error = RegOpenKeyExW(root, path, 0, 3 | view, &key);
    if (error)
        return error;
    unsigned size = 0;
    error = RegQueryValueExW(key, name, NULL, NULL, NULL, &size);
    if (!error) {
        struct Cleared *item = remember(all, root, view, path, name, size);
        error = item ? RegQueryValueExW(key, name, NULL, &item->kind, item->data, &item->size) : NO_MEMORY;
        if (!error)
            error = RegDeleteValueW(key, name);
        if (!error)
            remembered(all, item);
        else
            discard(item);
    }
    RegCloseKey(key);
    return error;
}

// The key is empty of values and of keys when it goes itself. Its path grows
// and shrinks in one buffer.
static long clear_tree(struct Clearing *all, uintptr_t root, unsigned view, Unit *path, unsigned length,
                       unsigned depth) {
    uintptr_t key;
    long error = RegOpenKeyExW(root, path, 0, 0xb | view, &key);
    if (error)
        return error;
    Unit name[CLEAR_NAME];
    while (!error) {
        unsigned units = CLEAR_NAME;
        error = RegEnumKeyExW(key, 0, name, &units, NULL, NULL, NULL, NULL);
        if (error)
            break;
        if (depth == 32 || length + 1 + units >= CLEAR_PATH) {
            error = 206;
            break;
        }
        path[length] = '\\';
        for (unsigned i = 0; i <= units; ++i)
            path[length + 1 + i] = name[i];
        error = clear_tree(all, root, view, path, length + 1 + units, depth + 1);
        path[length] = 0;
    }
    if (error == NO_MORE)
        error = 0;
    while (!error) {
        unsigned units = CLEAR_NAME;
        error = RegEnumValueW(key, 0, name, &units, NULL, NULL, NULL, NULL);
        if (!error)
            error = clear_value(all, root, view, path, name);
    }
    RegCloseKey(key);
    if (error != NO_MORE)
        return error;
    struct Cleared *item = remember(all, root, view, path, NULL, 0);
    error = item ? RegDeleteKeyExW(root, path, view, 0) : NO_MEMORY;
    if (error)
        discard(item);
    else
        remembered(all, item);
    return error;
}

static void clear_done(struct Clearing *all, int restore) {
    while (all->first) {
        struct Cleared *item = all->first;
        all->first = item->next;
        uintptr_t key;
        if (restore) {
            // What the transaction could not take back itself is not replaced.
            long error = RegCreateKeyExW(item->root, item->path, 0, NULL, 0, 3 | item->view, NULL, &key, NULL);
            if (!error && !item->is_key && RegQueryValueExW(key, item->name, NULL, NULL, NULL, NULL) == 2)
                error = RegSetValueExW(key, item->name, 0, item->kind, item->data, item->size);
            if (!error)
                RegCloseKey(key);
            else
                OutputDebugStringA("[wxe-msi] an old registry entry could not be put back\n");
        }
        discard(item);
    }
    all->used = 0;
}

static int clear_request(unsigned input, unsigned output, struct Clearing *all) {
    unsigned header[3];
    Unit path[CLEAR_PATH], name[CLEAR_NAME];
    if (!read_bytes(input, header, sizeof header) || (header[0] & ~(0x13u | CLEAR_TREE)) || !header[1] ||
        header[1] >= 480 || header[2] >= 480 || ((header[0] & CLEAR_TREE) && header[2]) ||
        !read_bytes(input, path, header[1] * 2) || !read_bytes(input, name, header[2] * 2))
        return 0;
    path[header[1]] = name[header[2]] = 0;
    const uintptr_t root = 0x80000000u | (header[0] & 3);
    const unsigned view = header[0] & 16 ? 0x100 : 0x200;
    long error = header[0] & CLEAR_TREE ? clear_tree(all, root, view, path, header[1], 0)
                                        : clear_value(all, root, view, path, name);
    // There is no older version.
    unsigned status = error == 2 || error == 3 ? 0 : (unsigned)error;
    return send_bytes(output, (const Byte *)&status, sizeof status);
}
