// SPDX-License-Identifier: MIT
// IStorage and IStream of compound files. The whole tree is kept in memory.
// A transacted storage works on a copy of its elements and replaces those
// of its parent on Commit. The outermost storage writes the file.
#include "storage_com.h"

DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int __stdcall HeapFree(uintptr_t, u32, void *);
DISPATCH_IMPORT void __stdcall GetSystemTimeAsFileTime(void *);
void *__stdcall CoTaskMemAlloc(size_t);
void __stdcall CoTaskMemFree(void *);

void *stg_alloc(size_t n) { return HeapAlloc(GetProcessHeap(), 8, n ? n : 1); }
void stg_free(void *p) { if (p) HeapFree(GetProcessHeap(), 0, p); }

typedef struct {
    char busy;
    u8 dirty, scratch; // scratch: nobody can see the file, so it is not written
    u32 shift;
    StgStore *store;
    StgFile file;
    StgNode *tree;
} Document;
typedef struct Object {
    Storage base;
    u32 refs, mode, depth;
    Document *doc;
    struct Object *parent;
    StgNode *node, *origin; // origin: what a transacted storage was copied from
} Object;
typedef struct {
    ComStream base;
    u32 refs, mode;
    Object *parent;
    StgNode *node;
    u64 at;
} Cursor;
static const struct StorageMethods storage_methods;
static const struct StreamMethods stream_methods;

static void enter(Object *o) {
    while (__atomic_test_and_set(&o->doc->busy, __ATOMIC_ACQUIRE)) Sleep(0);
}
static u32 leave(Object *o, u32 hr) {
    __atomic_clear(&o->doc->busy, __ATOMIC_RELEASE);
    return hr;
}
static u64 now(void) {
    u32 t[2];
    GetSystemTimeAsFileTime(t);
    return t[0] | (u64)t[1] << 32;
}
// Elements vanish through Revert and DestroyElement of a storage above them.
static int alive(Object *o) {
    for (; o; o = o->parent)
        if (o->node->gone || (o->origin && o->origin->gone)) return 0;
    return 1;
}
static u32 usable(Object *o, int write) {
    if (!alive(o)) return STG_E_REVERTED;
    return write && !(o->mode & STGM_ACCESS) ? STG_E_ACCESSDENIED : 0;
}
static void changed(Object *o) {
    while (o->parent && !o->origin) o = o->parent;
    if (!o->origin) o->doc->dirty = 1;
}
static u32 write_document(Document *d) {
    if (!d->dirty || d->scratch) return 0;
    u32 hr = stg_load_all(&d->file, d->tree);
    if (hr) return hr;
    hr = stg_file_write(d->store, d->tree, d->shift);
    if (!hr) d->dirty = 0;
    return hr;
}
// Replaces the elements of a storage by copies of those of another.
static u32 replace_children(Document *d, StgNode *from, StgNode *to) {
    StgNode *copy = stg_node(STG_STORAGE, NULL);
    if (!copy) return STG_E_NOMEM;
    u32 hr = stg_copy_children(&d->file, from, copy);
    if (!hr) {
        stg_clear_children(to);
        to->children = copy->children;
        copy->children = NULL;
        for (StgNode *n = to->children; n; n = n->next) n->parent = to;
        __builtin_memcpy(to->clsid, from->clsid, 16);
        to->state = from->state;
        to->created = from->created;
        to->modified = from->modified;
    }
    stg_node_release(copy);
    return hr;
}

static u32 new_object(Document *d, Object *parent, StgNode *node, u32 mode, Object **out) {
    Object *o = stg_alloc(sizeof *o);
    if (!o) return STG_E_NOMEM;
    *o = (Object){{&storage_methods}, 1, mode, parent ? parent->depth + 1 : 0, d, parent, node, NULL};
    if (mode & STGM_TRANSACTED) {
        o->origin = node;
        o->node = stg_node(STG_STORAGE, node->name);
        u32 hr = o->node ? replace_children(d, node, o->node) : STG_E_NOMEM;
        if (hr) {
            stg_node_release(o->node);
            stg_free(o);
            return hr;
        }
    }
    ++node->refs;
    ++node->opened;
    if (parent) __atomic_add_fetch(&parent->refs, 1, __ATOMIC_RELAXED);
    *out = o;
    return 0;
}
static u32 __stdcall storage_add(Storage *s) { return __atomic_add_fetch(&((Object *)s)->refs, 1, __ATOMIC_RELAXED); }
static u32 __stdcall storage_release(Storage *s) {
    Object *o = (Object *)s, *parent = o->parent;
    Document *d = o->doc;
    u32 n = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    enter(o);
    StgNode *node = o->origin ? o->origin : o->node;
    if (!parent && !o->origin) write_document(d);
    --node->opened;
    if (o->origin) {
        o->node->gone = 1; // What was not committed is lost.
        stg_node_release(o->node);
    }
    stg_node_release(node);
    leave(o, 0);
    if (!parent) {
        stg_node_release(d->tree);
        stg_file_close(&d->file);
        d->store->close(d->store);
        stg_free(d);
    }
    stg_free(o);
    if (parent) storage_release(&parent->base);
    return 0;
}
static u32 __stdcall storage_query(Storage *s, const void *iid, void **out) {
    if (!out) return STG_E_BADPTR;
    *out = NULL;
    if (!iid) return 0x80004003;
    if (!stg_is_ole_id(iid, 0) && !stg_is_ole_id(iid, 0xb)) return E_NO_INTERFACE;
    storage_add(s);
    *out = s;
    return 0;
}

static u32 new_cursor(Object *parent, StgNode *node, u32 mode, u64 at, ComStream **out) {
    Cursor *c = stg_alloc(sizeof *c);
    if (!c) return STG_E_NOMEM;
    *c = (Cursor){{&stream_methods}, 1, mode, parent, node, at};
    ++node->refs;
    ++node->opened;
    storage_add(&parent->base);
    *out = &c->base;
    return 0;
}
static u32 element_mode(Object *parent, u32 mode, int storage, int create) {
    u32 allowed = STGM_ACCESS | STGM_SHARE | (create ? STGM_CREATE : 0) | (storage ? STGM_TRANSACTED : 0) | 0x300000;
    if ((mode & ~allowed) || (mode & STGM_ACCESS) == 3 || (mode & STGM_SHARE) != STGM_EXCLUSIVE) return STG_E_FLAG;
    u32 have = parent->mode & STGM_ACCESS, want = mode & STGM_ACCESS;
    return have == STGM_READWRITE || have == want ? 0 : STG_E_ACCESSDENIED;
}
// Finds or makes an element. The lock is held.
static u32 make_element(Object *o, const u16 *name, u32 mode, u8 kind, StgNode **out) {
    u32 hr = usable(o, 1);
    if (hr) return hr;
    if (kind == STG_STORAGE && o->depth >= STG_DEPTH) return STG_E_ACCESSDENIED;
    StgNode *old = stg_find(o->node, name);
    if (old && !(mode & STGM_CREATE)) return STG_E_EXISTS;
    if (old && old->opened) return STG_E_ACCESSDENIED;
    StgNode *n = stg_node(kind, name);
    if (!n) return STG_E_NOMEM;
    if (kind == STG_STORAGE) n->created = n->modified = now();
    if (old) {
        stg_detach(old);
        old->gone = 1;
        stg_node_release(old);
    }
    stg_insert(o->node, n);
    changed(o);
    *out = n;
    return 0;
}
static u32 find_element(Object *o, const u16 *name, u8 kind, StgNode **out) {
    u32 hr = usable(o, 0);
    if (hr) return hr;
    StgNode *n = stg_find(o->node, name);
    if (!n || n->kind != kind) return STG_E_FILENOTFOUND;
    if (n->opened) return STG_E_ACCESSDENIED;
    *out = n;
    return 0;
}
static u32 open_stream(Object *o, const u16 *name, u32 mode, int create, ComStream **out) {
    if (!out) return STG_E_BADPTR;
    *out = NULL;
    if (!stg_name_length(name)) return STG_E_NAME;
    StgNode *n = NULL;
    u32 hr = element_mode(o, mode, 0, create);
    if (hr) return hr;
    enter(o);
    hr = create ? make_element(o, name, mode, STG_STREAM, &n) : find_element(o, name, STG_STREAM, &n);
    if (!hr) hr = stg_load(&o->doc->file, n);
    if (!hr) hr = new_cursor(o, n, mode, 0, out);
    return leave(o, hr);
}
static u32 open_storage(Object *o, const u16 *name, u32 mode, int create, Storage **out) {
    if (!out) return STG_E_BADPTR;
    *out = NULL;
    if (!stg_name_length(name)) return STG_E_NAME;
    StgNode *n = NULL;
    u32 hr = element_mode(o, mode, 1, create);
    if (hr) return hr;
    enter(o);
    hr = create ? make_element(o, name, mode, STG_STORAGE, &n) : find_element(o, name, STG_STORAGE, &n);
    if (!hr) hr = new_object(o->doc, o, n, mode, (Object **)out);
    return leave(o, hr);
}
static u32 __stdcall storage_create_stream(Storage *s, const u16 *name, u32 mode, u32 r1, u32 r2, ComStream **out) {
    if (out) *out = NULL;
    return r1 || r2 ? STG_E_INVALIDPARAM : open_stream((Object *)s, name, mode, 1, out);
}
static u32 __stdcall storage_open_stream(Storage *s, const u16 *name, void *r1, u32 mode, u32 r2, ComStream **out) {
    if (out) *out = NULL;
    return r1 || r2 ? STG_E_INVALIDPARAM : open_stream((Object *)s, name, mode, 0, out);
}
static u32 __stdcall storage_create_storage(Storage *s, const u16 *name, u32 mode, u32 r1, u32 r2, Storage **out) {
    if (out) *out = NULL;
    return r1 || r2 ? STG_E_INVALIDPARAM : open_storage((Object *)s, name, mode, 1, out);
}
static u32 __stdcall storage_open_storage(Storage *s, const u16 *name, Storage *priority, u32 mode, u16 **exclude,
                                          u32 reserved, Storage **out) {
    if (out) *out = NULL;
    if (reserved) return STG_E_INVALIDPARAM;
    if (priority || exclude) return STG_E_UNIMPLEMENTED;
    return open_storage((Object *)s, name, mode, 0, out);
}

static u32 __stdcall storage_commit(Storage *s, u32 flags) {
    Object *o = (Object *)s;
    if (flags & ~0xfu) return STG_E_FLAG;
    enter(o);
    u32 hr = usable(o, 1);
    if (!hr && o->origin) {
        hr = replace_children(o->doc, o->node, o->origin);
        if (!hr) {
            if (o->parent) changed(o->parent);
            else o->doc->dirty = 1;
        }
    }
    if (!hr && !o->parent) hr = write_document(o->doc);
    return leave(o, hr);
}
static u32 __stdcall storage_revert(Storage *s) {
    Object *o = (Object *)s;
    enter(o);
    u32 hr = usable(o, 0);
    if (!hr && o->origin) hr = replace_children(o->doc, o->origin, o->node);
    return leave(o, hr);
}
static u32 __stdcall storage_destroy(Storage *s, const u16 *name) {
    Object *o = (Object *)s;
    if (!stg_name_length(name)) return STG_E_NAME;
    enter(o);
    u32 hr = usable(o, 1);
    StgNode *n = hr ? NULL : stg_find(o->node, name);
    if (!hr && !n) hr = STG_E_FILENOTFOUND;
    if (!hr) {
        stg_detach(n);
        n->gone = 1;
        stg_node_release(n);
        changed(o);
    }
    return leave(o, hr);
}
static u32 __stdcall storage_rename(Storage *s, const u16 *from, const u16 *to) {
    Object *o = (Object *)s;
    u32 length = stg_name_length(to);
    if (!stg_name_length(from) || !length) return STG_E_NAME;
    enter(o);
    u32 hr = usable(o, 1);
    StgNode *n = hr ? NULL : stg_find(o->node, from), *other = hr ? NULL : stg_find(o->node, to);
    if (!hr) hr = !n ? STG_E_FILENOTFOUND : n->opened || (other && other != n) ? STG_E_ACCESSDENIED : 0;
    if (!hr) {
        stg_detach(n);
        __builtin_memcpy(n->name, to, (length + 1) * sizeof(u16));
        stg_insert(o->node, n);
        changed(o);
    }
    return leave(o, hr);
}
static u32 __stdcall storage_times(Storage *s, const u16 *name, const u64 *created, const u64 *accessed, const u64 *modified) {
    Object *o = (Object *)s;
    (void)accessed; // The format has no such time.
    enter(o);
    u32 hr = usable(o, 1);
    StgNode *n = hr ? NULL : name ? stg_find(o->node, name) : o->node;
    if (!hr && !n) hr = STG_E_FILENOTFOUND;
    if (!hr && n->kind != STG_STREAM) {
        if (created) __builtin_memcpy(&n->created, created, 8);
        if (modified) __builtin_memcpy(&n->modified, modified, 8);
        changed(o);
    }
    return leave(o, hr);
}
static u32 __stdcall storage_set_class(Storage *s, const void *id) {
    Object *o = (Object *)s;
    if (!id) return STG_E_BADPTR;
    enter(o);
    u32 hr = usable(o, 1);
    if (!hr) {
        __builtin_memcpy(o->node->clsid, id, 16);
        changed(o);
    }
    return leave(o, hr);
}
static u32 __stdcall storage_set_state(Storage *s, u32 bits, u32 mask) {
    Object *o = (Object *)s;
    enter(o);
    u32 hr = usable(o, 1);
    if (!hr) {
        o->node->state = (o->node->state & ~mask) | (bits & mask);
        changed(o);
    }
    return leave(o, hr);
}
static u32 copy_name(const u16 *name, u16 **out) {
    size_t n = 0;
    while (name[n]) ++n;
    u16 *copy = CoTaskMemAlloc((n + 1) * sizeof *copy);
    if (!copy) return STG_E_NOMEM;
    __builtin_memcpy(copy, name, (n + 1) * sizeof *copy);
    *out = copy;
    return 0;
}
static u32 describe(StgNode *n, const u16 *name, u32 mode, u32 flags, StorageStat *out) {
    *out = (StorageStat){.type = n->kind == STG_STREAM ? 2 : 1, .size = n->kind == STG_STREAM ? n->size : 0,
                         .modified = n->modified, .created = n->created, .mode = mode, .state = n->state};
    __builtin_memcpy(out->clsid, n->clsid, 16);
    return flags & 1 ? 0 : copy_name(name ? name : n->name, &out->name);
}
static u32 __stdcall storage_stat(Storage *s, StorageStat *out, u32 flags) {
    Object *o = (Object *)s;
    if (!out) return STG_E_BADPTR;
    if (flags & ~3u) return STG_E_FLAG;
    enter(o);
    u32 hr = usable(o, 0);
    if (!hr) hr = describe(o->node, o->parent ? NULL : stg_store_name(o->doc->store), o->mode, flags, out);
    return leave(o, hr);
}

// Copies go through the interface of the destination, which can belong to
// another program part or to this document. So work on a copy without a lock.
static int listed(u16 **names, const u16 *name) {
    for (; names && *names; ++names)
        if (!stg_order(*names, name)) return 1;
    return 0;
}
static u32 copy_element(StgNode *n, const u16 *name, Storage *to);
static u32 copy_elements(StgNode *from, Storage *to, u16 **exclude, int streams, int storages) {
    u32 hr = to->v->set_class(to, from->clsid);
    if (!hr) hr = to->v->set_state(to, from->state, ~0u);
    for (StgNode *n = from->children; !hr && n; n = n->next)
        if ((n->kind == STG_STREAM ? streams : storages) && !listed(exclude, n->name)) hr = copy_element(n, n->name, to);
    return hr;
}
static u32 copy_element(StgNode *n, const u16 *name, Storage *to) {
    if (n->kind == STG_STREAM) {
        ComStream *s = NULL;
        u32 hr = to->v->create_stream(to, name, STGM_CREATE | STGM_WRITE | STGM_EXCLUSIVE, 0, 0, &s);
        if (hr) return hr;
        u32 done = 0;
        if (n->size) hr = s->v->write(s, n->data->bytes, (u32)n->size, &done);
        s->v->release(s);
        return hr ? hr : done == n->size ? 0 : STG_E_FULL;
    }
    Storage *s = NULL;
    u32 hr = to->v->create_storage(to, name, STGM_READWRITE | STGM_EXCLUSIVE, 0, 0, &s);
    if (hr == STG_E_EXISTS) hr = to->v->open_storage(to, name, NULL, STGM_READWRITE | STGM_EXCLUSIVE, NULL, 0, &s);
    if (hr) return hr;
    hr = copy_elements(n, s, NULL, 1, 1);
    s->v->release(s);
    return hr;
}
static u32 __stdcall storage_copy(Storage *s, u32 count, const void *ids, u16 **exclude, Storage *to) {
    Object *o = (Object *)s;
    if (!to || (count && !ids)) return STG_E_BADPTR;
    int streams = 1, storages = 1;
    for (u32 i = 0; i < count; ++i) {
        const u8 *id = (const u8 *)ids + 16 * i;
        if (stg_is_ole_id(id, 0xc)) streams = 0;
        if (stg_is_ole_id(id, 0xb)) storages = 0;
    }
    StgNode *copy = stg_node(STG_STORAGE, NULL);
    if (!copy) return STG_E_NOMEM;
    enter(o);
    u32 hr = usable(o, 0);
    if (!hr) hr = leave(o, replace_children(o->doc, o->node, copy));
    else leave(o, 0);
    if (!hr) hr = copy_elements(copy, to, exclude, streams, storages);
    stg_node_release(copy);
    return hr;
}
static u32 __stdcall storage_move(Storage *s, const u16 *name, Storage *to, const u16 *target, u32 flags) {
    Object *o = (Object *)s;
    if (!stg_name_length(name) || !stg_name_length(target)) return STG_E_NAME;
    if (!to) return STG_E_BADPTR;
    if (flags > 1) return STG_E_FLAG;
    StgNode *whole = stg_node(STG_STORAGE, NULL), one = {0};
    if (!whole) return STG_E_NOMEM;
    enter(o);
    u32 hr = usable(o, !flags);
    StgNode *n = hr ? NULL : stg_find(o->node, name);
    if (!hr && !n) hr = STG_E_FILENOTFOUND;
    if (!hr && n->opened) hr = STG_E_ACCESSDENIED;
    if (!hr) { // A list with only this element.
        one.children = n;
        StgNode *next = n->next;
        n->next = NULL;
        hr = stg_copy_children(&o->doc->file, &one, whole);
        n->next = next;
    }
    leave(o, 0);
    if (!hr) hr = copy_element(whole->children, target, to);
    stg_node_release(whole);
    return hr || flags ? hr : s->v->destroy(s, name);
}

// IEnumSTATSTG: the elements at the time of EnumElements.
typedef struct Elements {
    const void *const *v;
    u32 refs, count, at;
    StorageStat list[];
} Elements;
static const void *const elements_methods[];
static u32 __stdcall elements_query(Elements *e, const void *iid, void **out) {
    if (!out) return STG_E_BADPTR;
    *out = NULL;
    if (!iid || (!stg_is_ole_id(iid, 0) && !stg_is_ole_id(iid, 0xd))) return E_NO_INTERFACE;
    __atomic_add_fetch(&e->refs, 1, __ATOMIC_RELAXED);
    *out = e;
    return 0;
}
static u32 __stdcall elements_add(Elements *e) { return __atomic_add_fetch(&e->refs, 1, __ATOMIC_RELAXED); }
static u32 __stdcall elements_release(Elements *e) {
    u32 n = __atomic_sub_fetch(&e->refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    for (u32 i = 0; i < e->count; ++i) CoTaskMemFree(e->list[i].name);
    stg_free(e);
    return 0;
}
static u32 __stdcall elements_next(Elements *e, u32 want, StorageStat *out, u32 *done) {
    u32 n = 0, hr = 0;
    if (!out) return STG_E_BADPTR;
    if (!done && want != 1) return STG_E_INVALIDPARAM;
    for (; !hr && n < want && e->at < e->count; ++n) {
        out[n] = e->list[e->at];
        hr = copy_name(e->list[e->at++].name, &out[n].name);
    }
    if (done) *done = n;
    return hr ? hr : n < want;
}
static u32 __stdcall elements_skip(Elements *e, u32 n) {
    u32 left = e->count - e->at;
    e->at += n < left ? n : left;
    return n > left;
}
static u32 __stdcall elements_reset(Elements *e) { e->at = 0; return 0; }
static u32 __stdcall elements_clone(Elements *e, Elements **out) {
    if (!out) return STG_E_BADPTR;
    *out = NULL;
    Elements *c = stg_alloc(sizeof *c + e->count * sizeof *c->list);
    if (!c) return STG_E_NOMEM;
    *c = (Elements){.v = elements_methods, .refs = 1, .at = e->at};
    u32 hr = 0;
    for (; !hr && c->count < e->count; ++c->count) {
        c->list[c->count] = e->list[c->count];
        c->list[c->count].name = NULL;
        hr = copy_name(e->list[c->count].name, &c->list[c->count].name);
    }
    if (hr) elements_release(c);
    else *out = c;
    return hr;
}
static const void *const elements_methods[] = {
    elements_query, elements_add, elements_release, elements_next, elements_skip, elements_reset, elements_clone
};
static u32 __stdcall storage_elements(Storage *s, u32 r1, void *r2, u32 r3, void **out) {
    Object *o = (Object *)s;
    if (!out) return STG_E_BADPTR;
    *out = NULL;
    if (r1 || r2 || r3) return STG_E_INVALIDPARAM;
    enter(o);
    u32 count = 0, hr = usable(o, 0);
    if (hr) return leave(o, hr);
    for (StgNode *n = o->node->children; n; n = n->next) ++count;
    Elements *e = stg_alloc(sizeof *e + count * sizeof *e->list);
    if (!e) return leave(o, STG_E_NOMEM);
    e->v = elements_methods;
    e->refs = 1;
    for (StgNode *n = o->node->children; !hr && n; n = n->next) hr = describe(n, NULL, 0, 0, &e->list[e->count++]);
    leave(o, 0);
    if (hr) elements_release(e);
    else *out = e;
    return hr;
}
static const struct StorageMethods storage_methods = {
    storage_query, storage_add, storage_release, storage_create_stream, storage_open_stream, storage_create_storage,
    storage_open_storage, storage_copy, storage_move, storage_commit, storage_revert, storage_elements,
    storage_destroy, storage_rename, storage_times, storage_set_class, storage_set_state, storage_stat
};

static u32 stream_usable(Cursor *c, int write) {
    if (c->node->gone || !alive(c->parent)) return STG_E_REVERTED;
    return (write ? c->mode & STGM_ACCESS : (c->mode & STGM_ACCESS) != STGM_WRITE) ? 0 : STG_E_ACCESSDENIED;
}
static u32 __stdcall stream_query(ComStream *s, const void *iid, void **out) {
    if (!out) return STG_E_BADPTR;
    *out = NULL;
    if (!iid) return 0x80004003;
    if (!stg_is_ole_id(iid, 0) && !stg_is_ole_id(iid, 0xc) &&
        !stg_is_id(iid, 0x0c733a30, 0x11ce2a1c, 0xaa00e5ad, 0x3d774400)) // ISequentialStream
        return E_NO_INTERFACE;
    s->v->add(s);
    *out = s;
    return 0;
}
static u32 __stdcall stream_add(ComStream *s) { return __atomic_add_fetch(&((Cursor *)s)->refs, 1, __ATOMIC_RELAXED); }
static u32 __stdcall stream_release(ComStream *s) {
    Cursor *c = (Cursor *)s;
    Object *parent = c->parent;
    u32 n = __atomic_sub_fetch(&c->refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    enter(parent);
    --c->node->opened;
    stg_node_release(c->node);
    leave(parent, 0);
    stg_free(c);
    storage_release(&parent->base);
    return 0;
}
static u32 __stdcall stream_read(ComStream *s, void *out, u32 n, u32 *done) {
    Cursor *c = (Cursor *)s;
    if (done) *done = 0;
    if (!out && n) return STG_E_BADPTR;
    enter(c->parent);
    u32 hr = stream_usable(c, 0);
    u64 left = !hr && c->at < c->node->size ? c->node->size - c->at : 0;
    u32 take = n < left ? n : (u32)left;
    if (take) __builtin_memcpy(out, c->node->data->bytes + c->at, take);
    c->at += take;
    if (done) *done = take;
    return leave(c->parent, hr);
}
static u32 __stdcall stream_write(ComStream *s, const void *in, u32 n, u32 *done) {
    Cursor *c = (Cursor *)s;
    if (done) *done = 0;
    if (!in && n) return STG_E_BADPTR;
    enter(c->parent);
    u32 hr = stream_usable(c, 1);
    if (!hr && n) hr = c->at + n > c->node->size ? stg_resize(c->node, c->at + n) : stg_unique(c->node);
    if (!hr && n) {
        __builtin_memcpy(c->node->data->bytes + c->at, in, n);
        c->at += n;
        changed(c->parent);
    }
    if (!hr && done) *done = n;
    return leave(c->parent, hr);
}
static u32 __stdcall stream_seek(ComStream *s, int64_t move, u32 origin, u64 *out) {
    Cursor *c = (Cursor *)s;
    if (origin > 2) return STG_E_UNIMPLEMENTED;
    enter(c->parent);
    u32 hr = c->node->gone || !alive(c->parent) ? STG_E_REVERTED : 0;
    int64_t at = 0;
    if (!hr && (__builtin_add_overflow((int64_t)(origin == 1 ? c->at : origin ? c->node->size : 0), move, &at) || at < 0))
        hr = STG_E_UNIMPLEMENTED;
    if (!hr) c->at = (u64)at;
    if (out) *out = c->at;
    return leave(c->parent, hr);
}
static u32 __stdcall stream_resize(ComStream *s, u64 size) {
    Cursor *c = (Cursor *)s;
    enter(c->parent);
    u32 hr = stream_usable(c, 1);
    if (!hr && size != c->node->size) hr = stg_resize(c->node, size);
    if (!hr) changed(c->parent);
    return leave(c->parent, hr);
}
static u32 __stdcall stream_copy(ComStream *s, ComStream *to, u64 want, u64 *read, u64 *written) {
    u64 in = 0, out = 0;
    u32 hr = 0;
    if (!to) return STG_E_BADPTR;
    u8 *part = stg_alloc(1 << 16);
    if (!part) return STG_E_NOMEM;
    while (!hr && in < want) {
        u32 got = 0, put = 0, n = want - in < 1 << 16 ? (u32)(want - in) : 1 << 16;
        hr = s->v->read(s, part, n, &got);
        if (hr & 0x80000000u || !got) break;
        in += got;
        hr = to->v->write(to, part, got, &put);
        out += put;
        if (!hr && put != got) hr = STG_E_FULL;
    }
    stg_free(part);
    if (read) *read = in;
    if (written) *written = out;
    return hr;
}
// The storage above decides when changes reach the file.
static u32 __stdcall stream_commit(ComStream *s, u32 flags) {
    Cursor *c = (Cursor *)s;
    if (flags & ~0xfu) return STG_E_FLAG;
    enter(c->parent);
    return leave(c->parent, c->node->gone || !alive(c->parent) ? STG_E_REVERTED : 0);
}
static u32 __stdcall stream_revert(ComStream *s) { (void)s; return 0; }
static u32 __stdcall stream_region(ComStream *s, u64 at, u64 n, u32 kind) {
    (void)s; (void)at; (void)n; (void)kind;
    return STG_E_UNIMPLEMENTED;
}
static u32 __stdcall stream_stat(ComStream *s, StorageStat *out, u32 flags) {
    Cursor *c = (Cursor *)s;
    if (!out) return STG_E_BADPTR;
    if (flags & ~3u) return STG_E_FLAG;
    enter(c->parent);
    u32 hr = c->node->gone || !alive(c->parent) ? STG_E_REVERTED : 0;
    if (!hr) hr = describe(c->node, NULL, c->mode, flags, out);
    return leave(c->parent, hr);
}
static u32 __stdcall stream_clone(ComStream *s, ComStream **out) {
    Cursor *c = (Cursor *)s;
    if (!out) return STG_E_BADPTR;
    *out = NULL;
    enter(c->parent);
    u32 hr = c->node->gone || !alive(c->parent) ? STG_E_REVERTED : 0;
    if (!hr) hr = new_cursor(c->parent, c->node, c->mode, c->at, out);
    return leave(c->parent, hr);
}
static const struct StreamMethods stream_methods = {
    stream_query, stream_add, stream_release, stream_read, stream_write, stream_seek, stream_resize, stream_copy,
    stream_commit, stream_revert, stream_region, stream_region, stream_stat, stream_clone
};

u32 stg_open_root(StgStore *store, u32 mode, int create, u32 shift, Storage **out) {
    Document *d = stg_alloc(sizeof *d);
    u32 hr = d ? 0 : STG_E_NOMEM;
    if (!hr) {
        d->store = store;
        d->shift = shift;
        if (create) {
            d->tree = stg_node(STG_ROOT, NULL);
            hr = d->tree ? stg_file_write(store, d->tree, shift) : STG_E_NOMEM;
            // Nobody else can open the file, and it is deleted in the end.
            d->scratch = (mode & STGM_DELETEONRELEASE) && (mode & STGM_SHARE) == STGM_EXCLUSIVE;
        } else {
            hr = stg_file_open(&d->file, store, &d->tree);
            d->shift = d->file.shift;
        }
    }
    if (!hr) hr = new_object(d, NULL, d->tree, mode, (Object **)out);
    if (!hr) return 0;
    if (d) {
        stg_node_release(d->tree);
        stg_file_close(&d->file);
        stg_free(d);
    }
    store->close(store);
    return hr;
}
