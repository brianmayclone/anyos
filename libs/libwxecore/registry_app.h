// SPDX-License-Identifier: MIT
// Application hives (RegLoadAppKey). Their keys have paths like all others,
// below A<id> in place of a predefined hive, but no files: programs keep
// many thousand small values there. The contents live in a section that every
// process with the same hive shares, and go back to the file with
// RegFlushKey, the last handle of a process and its end.
#pragma once

OS void *VirtualAlloc(void *, size_t, unsigned, unsigned);
OS Handle CreateMutexW(const void *, int, const Unit *);
OS int ReleaseMutex(Handle);
unsigned __stdcall WaitForSingleObject(Handle, unsigned);
OS Handle CreateFileMappingW(Handle, void *, unsigned, unsigned, unsigned, const Unit *);
OS void *MapViewOfFile(Handle, unsigned, unsigned, unsigned, size_t);
OS int UnmapViewOfFile(const void *);
OS unsigned GetFullPathNameW(const Unit *, unsigned, Unit *, Unit **);
OS unsigned GetCurrentThreadId(void);
OS void Sleep(unsigned);
OS void SetLastError(unsigned);
OS void GetSystemTimeAsFileTime(void *);

enum { APP_BYTES = 128 << 20, APP_CHUNK = 1 << 20, APP_MAGIC = 0x48505041, APP_CLASSES = 44, APP_ID = 16,
       APP_FIND = 0x5e000000, APP_FINDS = 64, NOT_EMPTY = 145, EXISTS = 183 };

// All references are offsets, as every process has its own address.
typedef struct {
    uint32_t name, ref, size, room; // a key: its node. A value: data, bytes and the space there
} AppEntry;
typedef struct {
    uint32_t entries, count, room, written[2];
} AppNode;
typedef struct {
    uint32_t magic, exclusive, used, committed, dirty, root, spare[APP_CLASSES];
    Unit file[520];
} AppStore;
typedef struct {
    Unit id[APP_ID + 1];
    Handle section, mutex;
    AppStore *store;
    unsigned handles, held;
} App;
static App apps[16];
static struct { unsigned used, app, node, next; } app_finds[APP_FINDS];

// One lock for the table, held during each access, and one between processes.
static unsigned app_busy, app_owner, app_depth;
static void app_lock(void) {
    unsigned me = GetCurrentThreadId();
    if (__atomic_load_n(&app_owner, __ATOMIC_RELAXED) != me) {
        for (unsigned spins = 0; __atomic_exchange_n(&app_busy, 1, __ATOMIC_ACQUIRE);)
            if (++spins & 255) __asm__ volatile("pause");
            else Sleep(1);
        __atomic_store_n(&app_owner, me, __ATOMIC_RELAXED);
    }
    ++app_depth;
}
static void app_unlock(void) {
    if (--app_depth) return;
    __atomic_store_n(&app_owner, 0, __ATOMIC_RELAXED);
    __atomic_store_n(&app_busy, 0, __ATOMIC_RELEASE);
}

static int in_app(const Unit *path) {
    unsigned i = 0;
    for (; i < sizeof L"C:\\Windows\\WXE" / sizeof(Unit) - 1; ++i)
        if (path[i] != disk_root[i]) return 0;
    for (; i < ROOT_UNITS; ++i)
        if (path[i] != disk_root[i] && path[i] != ram_root[i]) return 0;
    return path[i] == '\\' && path[i + 1] == 'A';
}
static App *app_enter(const Unit *path, const Unit **rest) {
    app_lock();
    for (App *a = apps; a < apps + 16; ++a) {
        unsigned i = 0;
        if (!a->store) continue;
        while (i < APP_ID && a->id[i] == path[ROOT_UNITS + 2 + i]) ++i;
        if (i < APP_ID) continue;
        if (!a->held++) WaitForSingleObject(a->mutex, ~0u);
        *rest = path + ROOT_UNITS + 2 + APP_ID;
        return a;
    }
    app_unlock();
    SetLastError(PATH_NOT_FOUND);
    return NULL;
}
static void app_leave(App *a) {
    if (!--a->held) ReleaseMutex(a->mutex);
    app_unlock();
}
static void *app_at(const App *a, uint32_t at) { return (uint8_t *)a->store + at; }

// Blocks of 16, 24, 32, 48, 64, 96 ... bytes. A free one starts with the next.
static unsigned app_class(unsigned need, unsigned *room) {
    unsigned c = 0;
    for (*room = 16; *room < need; ++c) *room = c & 1 ? *room / 3 * 4 : *room / 2 * 3;
    return c;
}
static uint32_t app_alloc(App *a, unsigned need, uint32_t *space) {
    AppStore *s = a->store;
    unsigned room, c = app_class(need, &room);
    if (c >= APP_CLASSES) return 0;
    uint32_t at = s->spare[c];
    if (at) s->spare[c] = *(uint32_t *)app_at(a, at);
    else {
        if (room > APP_BYTES - s->used) return 0;
        while (s->committed < s->used + room) {
            if (!VirtualAlloc(app_at(a, s->committed), APP_CHUNK, 0x1000, 4)) return 0;
            s->committed += APP_CHUNK;
        }
        at = s->used;
        s->used += room;
    }
    if (space) *space = room;
    return at;
}
static void app_free(App *a, uint32_t at, unsigned bytes) {
    unsigned room, c = app_class(bytes, &room);
    if (!at) return;
    *(uint32_t *)app_at(a, at) = a->store->spare[c];
    a->store->spare[c] = at;
}
static uint32_t app_node(App *a) {
    uint32_t at = app_alloc(a, sizeof(AppNode), NULL);
    if (at) {
        AppNode *node = app_at(a, at);
        *node = (AppNode){0};
        GetSystemTimeAsFileTime(node->written);
    }
    return at;
}

// Entries are sorted by their encoded name, which is plain ASCII. They keep
// the spelling of their creator, which has no part in the order.
static unsigned app_capital(unsigned c) { return c >= 'a' && c <= 'z' ? c - 32 : c; }
static int app_order(const App *a, uint32_t name, const Unit *part, unsigned units) {
    const uint8_t *s = app_at(a, name);
    for (unsigned i = 0; i < units; ++i)
        if (s[i] != part[i] && app_capital(s[i]) != app_capital(part[i]))
            return app_capital(s[i]) < app_capital(part[i]) ? -1 : 1;
    return s[units] ? 1 : 0;
}
static int app_find(const App *a, const AppNode *node, const Unit *part, unsigned units, unsigned *at) {
    const AppEntry *list = app_at(a, node->entries);
    unsigned low = 0, high = node->count;
    while (low < high) {
        unsigned middle = (low + high) / 2;
        int order = app_order(a, list[middle].name, part, units);
        if (!order) {
            *at = middle;
            return 1;
        }
        if (order < 0) low = middle + 1;
        else high = middle;
    }
    *at = low;
    return 0;
}

// Where a path leads. `node` holds the last component, unless it is empty:
// then the path names the hive. Without a node, a key above is missing.
typedef struct {
    AppNode *node;
    const Unit *part;
    unsigned units, at;
    int found;
} AppPlace;
static AppPlace app_walk(const App *a, const Unit *rest) {
    AppPlace p = {.node = app_at(a, a->store->root), .found = 1};
    while (*rest == '\\' && rest[1]) {
        if (p.units) {
            const AppEntry *e = (AppEntry *)app_at(a, p.node->entries) + p.at;
            if (!p.found || *p.part == 'V' || *p.part == 'S') return (AppPlace){0};
            p.node = app_at(a, e->ref);
        }
        p.part = ++rest;
        while (*rest && *rest != '\\') ++rest;
        p.units = (unsigned)(rest - p.part);
        p.found = app_find(a, p.node, p.part, p.units, &p.at);
    }
    return p;
}
static AppEntry *app_entry(const App *a, const AppPlace *p) {
    return p->node && p->units && p->found ? (AppEntry *)app_at(a, p->node->entries) + p->at : NULL;
}
static void app_touch(App *a, AppNode *node) {
    a->store->dirty = 1;
    GetSystemTimeAsFileTime(node->written);
}
static AppEntry *app_insert(App *a, const AppPlace *p) {
    AppNode *node = p->node;
    if (node->count == node->room) {
        uint32_t space, grown = app_alloc(a, (node->count + 1) * sizeof(AppEntry), &space);
        if (!grown) return NULL;
        copy(app_at(a, grown), app_at(a, node->entries), node->count * sizeof(AppEntry));
        app_free(a, node->entries, node->room * sizeof(AppEntry));
        node->entries = grown;
        node->room = space / sizeof(AppEntry);
    }
    uint32_t name = app_alloc(a, p->units + 1, NULL);
    if (!name) return NULL;
    uint8_t *text = app_at(a, name);
    for (unsigned i = 0; i < p->units; ++i) text[i] = (uint8_t)p->part[i];
    text[p->units] = 0;
    AppEntry *list = app_at(a, node->entries);
    for (unsigned i = node->count++; i > p->at; --i) list[i] = list[i - 1];
    list[p->at] = (AppEntry){.name = name};
    return list + p->at;
}
static void app_remove(App *a, const AppPlace *p) {
    AppNode *node = p->node;
    AppEntry *list = app_at(a, node->entries);
    unsigned units = 0;
    for (const uint8_t *s = app_at(a, list[p->at].name); s[units];) ++units;
    app_free(a, list[p->at].name, units + 1);
    --node->count;
    for (unsigned i = p->at; i < node->count; ++i) list[i] = list[i + 1];
    app_touch(a, node);
}

static int app_result(App *a, unsigned error) {
    app_leave(a);
    if (error) SetLastError(error);
    return !error;
}
static unsigned app_missing(const AppPlace *p) { return p->node ? MISSING : PATH_NOT_FOUND; }
#ifdef _M_IX86
static void app_report(const Unit *path, int found) { (void)path, (void)found; }
#else
void wxe_report_key(const uint16_t *path, int found); // win32/error_report.h
static void app_report(const Unit *path, int found) { wxe_report_key(path, found); }
#endif

// A value or list as its file would hold it, in two pieces.
static int app_put(const Unit *path, const void *head, unsigned h, const void *data, unsigned n) {
    const Unit *rest;
    App *a = app_enter(path, &rest);
    if (!a) return 0;
    AppPlace p = app_walk(a, rest);
    if (!p.node || !p.units) return app_result(a, PATH_NOT_FOUND);
    AppEntry *e = app_entry(a, &p);
    uint32_t space = e ? e->room : 0, at = e ? e->ref : 0;
    if (space < h + n || space / 4 > h + n) {
        at = app_alloc(a, h + n, &space);
        if (!at || (!e && !(e = app_insert(a, &p)))) {
            app_free(a, at, h + n);
            return app_result(a, 8);
        }
        app_free(a, e->ref, e->room);
    }
    copy(app_at(a, at), head, h);
    copy((uint8_t *)app_at(a, at) + h, data, n);
    e->ref = at;
    e->size = h + n;
    e->room = space;
    app_touch(a, p.node);
    return app_result(a, 0);
}
// Copy up to `capacity` bytes from `skip` on. *size is that of the whole.
static int app_get(const Unit *path, unsigned skip, void *out, unsigned capacity, unsigned *size) {
    const Unit *rest;
    App *a = app_enter(path, &rest);
    if (!a) return 0;
    AppPlace p = app_walk(a, rest);
    const AppEntry *e = app_entry(a, &p);
    if (!e || (*p.part != 'V' && *p.part != 'S')) {
        app_report(path, 0);
        return app_result(a, app_missing(&p));
    }
    app_report(path, 1);
    *size = e->size;
    if (skip < e->size) copy(out, (uint8_t *)app_at(a, e->ref) + skip,
                             e->size - skip < capacity ? e->size - skip : capacity);
    return app_result(a, 0);
}

// ---- The calls that the registry makes for its files
static unsigned key_attributes(const Unit *path) {
    if (!in_app(path)) return GetFileAttributesW(path);
    const Unit *rest;
    App *a = app_enter(path, &rest);
    if (!a) return ~0u;
    AppPlace p = app_walk(a, rest);
    app_report(path, p.node && p.found);
    int file = p.units && p.found && (*p.part == 'V' || *p.part == 'S');
    return app_result(a, p.node && p.found ? 0 : app_missing(&p)) ? file ? 0x80 : 16 : ~0u;
}
static int key_times(const Unit *path, unsigned out[9]) { // WIN32_FILE_ATTRIBUTE_DATA
    if (!in_app(path)) return GetFileAttributesExW(path, 0, out);
    const Unit *rest;
    App *a = app_enter(path, &rest);
    if (!a) return 0;
    AppPlace p = app_walk(a, rest);
    if (!p.node || !p.found) return app_result(a, app_missing(&p));
    const AppEntry *e = app_entry(a, &p);
    const AppNode *node = e && *p.part != 'V' && *p.part != 'S' ? app_at(a, e->ref) : p.node;
    for (unsigned i = 0; i < 9; ++i) out[i] = 0;
    out[0] = 16;
    for (unsigned i = 1; i < 7; ++i) out[i] = node->written[(i + 1) & 1];
    return app_result(a, 0);
}
static int key_mkdir(const Unit *path) {
    if (!in_app(path)) return CreateDirectoryW(path, NULL);
    const Unit *rest;
    App *a = app_enter(path, &rest);
    if (!a) return 0;
    AppPlace p = app_walk(a, rest);
    if (!p.node || p.found) return app_result(a, p.node ? EXISTS : PATH_NOT_FOUND);
    uint32_t node = app_node(a);
    AppEntry *e = node ? app_insert(a, &p) : NULL;
    if (!e) {
        app_free(a, node, sizeof(AppNode));
        return app_result(a, 8);
    }
    e->ref = node;
    app_touch(a, p.node);
    return app_result(a, 0);
}
static int key_rmdir(const Unit *path) {
    if (!in_app(path)) return RemoveDirectoryW(path);
    const Unit *rest;
    App *a = app_enter(path, &rest);
    if (!a) return 0;
    AppPlace p = app_walk(a, rest);
    if (p.node && !p.units) return app_result(a, DENIED); // the hive itself
    AppEntry *e = app_entry(a, &p);
    if (!e) return app_result(a, app_missing(&p));
    uint32_t at = e->ref;
    AppNode *node = app_at(a, at);
    if (node->count) return app_result(a, NOT_EMPTY);
    app_free(a, node->entries, node->room * sizeof(AppEntry));
    app_free(a, at, sizeof(AppNode));
    app_remove(a, &p);
    return app_result(a, 0);
}
static int key_unlink(const Unit *path) {
    if (!in_app(path)) return DeleteFileW(path);
    const Unit *rest;
    App *a = app_enter(path, &rest);
    if (!a) return 0;
    AppPlace p = app_walk(a, rest);
    AppEntry *e = app_entry(a, &p);
    if (!e || (*p.part != 'V' && *p.part != 'S')) return app_result(a, app_missing(&p));
    app_free(a, e->ref, e->room);
    app_remove(a, &p);
    return app_result(a, 0);
}
static int key_move(const Unit *from, const Unit *to, unsigned flags) {
    if (!in_app(from)) return MoveFileExW(from, to, flags);
    const Unit *rest;
    App *a = app_enter(from, &rest);
    if (!a) return 0;
    AppPlace p = app_walk(a, rest), q = app_walk(a, to + ROOT_UNITS + 2 + APP_ID);
    AppEntry *e = app_entry(a, &p);
    if (!e || !q.node || !q.units) return app_result(a, app_missing(&p));
    if (q.found) return app_result(a, EXISTS);
    AppEntry moved = *e, *fresh = app_insert(a, &q);
    if (!fresh) return app_result(a, 8);
    moved.name = fresh->name;
    *fresh = moved;
    app_touch(a, q.node);
    p = app_walk(a, rest); // The insertion may have moved it.
    app_remove(a, &p);
    return app_result(a, 0);
}

// Searches are numbered. Any change by this process ends them first.
typedef struct FindData FindData;
static int app_next(Handle search, FindData *data);
static Handle app_first(const Unit *path, FindData *data) {
    const Unit *rest;
    App *a = app_enter(path, &rest);
    if (!a) return (Handle)-1;
    AppPlace p = app_walk(a, rest);
    const AppEntry *e = app_entry(a, &p);
    unsigned error = !p.node || !p.found ? PATH_NOT_FOUND : 8, i = APP_FINDS;
    if (error == 8)
        for (i = 0; i < APP_FINDS && app_finds[i].used; ++i) {}
    if (i < APP_FINDS) {
        app_finds[i].used = 1;
        app_finds[i].app = (unsigned)(a - apps);
        app_finds[i].node = e ? e->ref : a->store->root;
        app_finds[i].next = 0;
        error = app_next(APP_FIND + i, data) ? 0 : MISSING;
        if (error) app_finds[i].used = 0;
    }
    return app_result(a, error) ? APP_FIND + i : (Handle)-1;
}
static int app_search(Handle h) { return h >= APP_FIND && h < APP_FIND + APP_FINDS; }
static int key_find_next(Handle h, FindData *data) {
    return app_search(h) ? app_next(h, data) : FindNextFileW(h, data);
}
static int key_find_close(Handle h) {
    if (!app_search(h)) return FindClose(h);
    app_lock();
    app_finds[h - APP_FIND].used = 0;
    app_unlock();
    return 1;
}
