// SPDX-License-Identifier: MIT
// Where keys and values are. Those that last are in the kernel's care: one
// file for the machine and one for each user, with the pages in use in memory
// (kernel/src/syscall/windows/hives). Volatile keys are files of a volume in
// memory, and application hives a section, see registry_app.h.
#pragma once

#ifdef _M_IX86
static unsigned registry_store(const void *call) { return wxe_call(0x336, (uintptr_t)call, 0, 0, 0); }
#else
OS unsigned WxeRegistryStore(const void *);
static unsigned registry_store(const void *call) { return WxeRegistryStore(call); }
#endif

enum { STORE_FIND = 1, STORE_GET, STORE_PUT, STORE_MAKE, STORE_REMOVE, STORE_MOVE, STORE_KEYS, STORE_VALUES,
       STORE_FLUSH, STORE_VOLATILE, STORE_FRESH = 1, STORE_LIST = 8192, STORE_FINDS = 64, STORE_FIND_FIRST = 0x5d000000 };
// The same for programs of 32 and 64 bits
typedef struct {
    uint32_t op, flags, length, skip;
    uint64_t path, data[2], out;
    uint32_t room, reserved, size[2];
} StoreCall;
_Static_assert(sizeof(StoreCall) == 64, "call of the registry");
typedef struct { uint32_t attributes, size, written[2]; } StoreFound;

static int in_store(const Unit *path) {
    for (unsigned i = 0; i < ROOT_UNITS; ++i)
        if (path[i] != disk_root[i]) return 0;
    return !path[ROOT_UNITS] || (path[ROOT_UNITS] == '\\' && path[ROOT_UNITS + 1] != 'A');
}
// Paths have only ASCII characters, see component().
static unsigned store_path(const Unit *path, uint8_t *out) {
    unsigned n = 0;
    path += ROOT_UNITS;
    if (*path == '\\') ++path;
    for (; path[n] && n < MAX_PATH_UNITS; ++n) out[n] = (uint8_t)path[n];
    return n;
}
// ~0 after an error, which GetLastError tells
static __attribute__((noinline)) unsigned store_call(StoreCall *call, const Unit *path) {
    uint8_t name[MAX_PATH_UNITS];
    call->length = store_path(path, name);
    call->path = (uintptr_t)name;
    return registry_store(call);
}
static int store_find(const Unit *path, StoreFound *found) {
    StoreCall call = {.op = STORE_FIND, .out = (uintptr_t)found, .room = sizeof *found};
    return store_call(&call, path) != ~0u;
}

// Whether a key of the volatile part exists
static int volatile_key(const Unit *path) {
    StoreCall call = {.op = STORE_VOLATILE};
    return store_call(&call, path) != ~0u;
}

// ---- The calls that the registry makes, whatever holds the key
static unsigned key_attributes(const Unit *path) {
    if (in_app(path)) return app_attributes(path);
    if (!in_store(path)) return GetFileAttributesW(path);
    StoreFound found;
    int there = store_find(path, &found);
    app_report(path, there);
    return there ? found.attributes : ~0u;
}
static int key_times(const Unit *path, unsigned out[9]) { // WIN32_FILE_ATTRIBUTE_DATA
    if (in_app(path)) return app_times(path, out);
    if (!in_store(path)) return GetFileAttributesExW(path, 0, out);
    StoreFound found;
    if (!store_find(path, &found)) return 0;
    out[0] = found.attributes;
    for (unsigned i = 1; i < 7; ++i) out[i] = found.written[(i + 1) & 1];
    out[7] = 0;
    out[8] = found.size;
    return 1;
}
static int key_mkdir(const Unit *path) {
    if (in_app(path)) return app_mkdir(path);
    if (!in_store(path)) return CreateDirectoryW(path, NULL);
    StoreCall call = {.op = STORE_MAKE};
    return store_call(&call, path) != ~0u;
}
static int key_rmdir(const Unit *path) {
    if (in_app(path)) return app_rmdir(path);
    if (!in_store(path)) return RemoveDirectoryW(path);
    StoreCall call = {.op = STORE_REMOVE};
    return store_call(&call, path) != ~0u;
}
static int key_unlink(const Unit *path) {
    if (in_app(path)) return app_unlink(path);
    if (!in_store(path)) return DeleteFileW(path);
    StoreCall call = {.op = STORE_REMOVE};
    return store_call(&call, path) != ~0u;
}
static __attribute__((noinline)) int store_move(const Unit *from, const Unit *to) {
    uint8_t name[MAX_PATH_UNITS];
    StoreCall call = {.op = STORE_MOVE, .data = {(uintptr_t)name}, .size = {store_path(to, name)}};
    return store_call(&call, from) != ~0u;
}
static int key_move(const Unit *from, const Unit *to, unsigned flags) {
    if (in_app(from)) return app_move(from, to);
    if (!in_store(from)) return MoveFileExW(from, to, flags);
    return store_move(from, to);
}
// Values and lists of a store, not of volatile keys
static int stored(const Unit *path) { return in_app(path) || in_store(path); }
// Written in two pieces. `fresh`: only if there is none
static int key_put(const Unit *path, const void *head, unsigned h, const void *data, unsigned n, int fresh) {
    if (in_app(path)) {
        if (fresh && app_attributes(path) != ~0u) {
            SetLastError(EXISTS);
            return 0;
        }
        return app_put(path, head, h, data, n);
    }
    StoreCall call = {.op = STORE_PUT, .flags = fresh ? STORE_FRESH : 0,
                      .data = {(uintptr_t)head, (uintptr_t)data}, .size = {h, n}};
    return store_call(&call, path) != ~0u;
}
// Copies up to `capacity` bytes from `skip` on. *size is that of the whole.
static int key_get(const Unit *path, unsigned skip, void *out, unsigned capacity, unsigned *size) {
    if (in_app(path)) return app_get(path, skip, out, capacity, size);
    StoreCall call = {.op = STORE_GET, .skip = skip, .out = (uintptr_t)out, .room = capacity};
    unsigned bytes = store_call(&call, path);
    app_report(path, bytes != ~0u);
    if (bytes != ~0u) *size = bytes;
    return bytes != ~0u;
}
static int store_flush(const Unit *path) {
    StoreCall call = {.op = STORE_FLUSH};
    return store_call(&call, path) != ~0u;
}

// ---- Listing. A search holds some entries, and asks for more after them.
enum { LIST_KEYS = 1, LIST_VALUES = 2 };
typedef struct {
    unsigned count, more; // answer of the kernel, then its entries
    uint8_t entries[STORE_LIST - 8];
} StoreList;
typedef struct {
    unsigned used, kinds, op, next, at, passed; // `passed`: values that were listed
    StoreList *list;
    Unit path[MAX_PATH_UNITS];
} StoreSearch;
static StoreSearch *store_searches[STORE_FINDS];

// Entry: attributes, size, time, length of the name, name
static int store_fill(StoreSearch *s) {
    uint8_t after[256];
    unsigned n = 0;
    if (s->op == STORE_KEYS && s->next) {
        const uint8_t *last = s->list->entries + s->at;
        copy(&n, last + 16, 4);
        copy(after, last + 20, n);
    }
    StoreCall call = {.op = s->op, .skip = s->passed, .out = (uintptr_t)s->list, .room = STORE_LIST,
                      .data = {(uintptr_t)after}, .size = {n}};
    s->next = 0;
    return store_call(&call, s->path) != ~0u;
}
static int store_next(StoreSearch *s, FindData *data) {
    while (s->next == s->list->count) {
        if (!s->list->more) {
            if (s->op == STORE_VALUES || !(s->kinds & LIST_VALUES)) {
                SetLastError(18); // ERROR_NO_MORE_FILES
                return 0;
            }
            s->op = STORE_VALUES;
            s->next = 0;
        }
        if (!store_fill(s)) return 0;
    }
    unsigned length;
    if (s->next) {
        copy(&length, s->list->entries + s->at + 16, 4);
        s->at += (20 + length + 3) & ~3u;
    } else s->at = 0;
    const uint8_t *entry = s->list->entries + s->at;
    copy(&length, entry + 16, 4);
    copy(&data->attributes, entry, 4);
    copy(&data->low, entry + 4, 4);
    copy(data->written, entry + 8, 8);
    data->high = 0;
    for (unsigned i = 0; i < length; ++i) data->name[i] = entry[20 + i];
    data->name[length] = 0;
    ++s->next;
    if (s->op == STORE_VALUES) ++s->passed;
    return 1;
}
static void store_close(unsigned i) {
    StoreSearch *s = store_searches[i];
    __atomic_store_n(&store_searches[i], NULL, __ATOMIC_RELEASE);
    HeapFree(GetProcessHeap(), 0, s);
}
static Handle store_first(const Unit *path, FindData *data, int kinds) {
    StoreSearch *s = HeapAlloc(GetProcessHeap(), 0, sizeof *s + sizeof *s->list), *none = NULL;
    unsigned i = 0, n = 0;
    if (s) {
        __builtin_memset(s, 0, sizeof *s);
        s->list = (StoreList *)(s + 1);
        s->list->count = s->list->more = 0;
        while (i < STORE_FINDS && !__atomic_compare_exchange_n(&store_searches[i], &none, s, 0,
                                                             __ATOMIC_ACQ_REL, __ATOMIC_RELAXED)) {
            none = NULL;
            ++i;
        }
    }
    if (!s || i == STORE_FINDS) {
        if (s) HeapFree(GetProcessHeap(), 0, s);
        SetLastError(8);
        return (Handle)-1;
    }
    do s->path[n] = path[n];
    while (path[n++]);
    s->kinds = (unsigned)kinds;
    s->op = kinds & LIST_KEYS ? STORE_KEYS : STORE_VALUES;
    if (store_fill(s) && store_next(s, data)) return STORE_FIND_FIRST + i;
    unsigned error = GetLastError();
    store_close(i);
    SetLastError(error == 18 ? MISSING : error);
    return (Handle)-1;
}
static int store_search(Handle h) { return h >= STORE_FIND_FIRST && h < STORE_FIND_FIRST + STORE_FINDS; }

static Handle key_find_first(const Unit *path, FindData *data, int kinds) {
    if (in_app(path)) return app_first(path, data);
    if (in_store(path)) return store_first(path, data, kinds);
    Unit pattern[MAX_PATH_UNITS + 2];
    unsigned n = 0;
    for (; path[n]; ++n) pattern[n] = path[n];
    pattern[n++] = '\\';
    pattern[n++] = '*';
    pattern[n] = 0;
    return FindFirstFileW(pattern, data);
}
static int key_find_next(Handle h, FindData *data) {
    return app_search(h) ? app_next(h, data) :
           store_search(h) ? store_next(store_searches[h - STORE_FIND_FIRST], data) : FindNextFileW(h, data);
}
static int key_find_close(Handle h) {
    if (app_search(h)) return app_close(h);
    if (!store_search(h)) return FindClose(h);
    store_close((unsigned)(h - STORE_FIND_FIRST));
    return 1;
}
