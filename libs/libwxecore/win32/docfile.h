// SPDX-License-Identifier: MIT
// Direct-mode IStorage. Stream cursors share a backing block and
// retain their document, so the final release can persist outstanding writes.
extern void *malloc(size_t);
extern void free(void *);
extern u16 wxe_uppercase(u16);
#include "cfb_writer.h"

typedef struct Document Document;
typedef struct Doc {
    void *const *vt;
    u32 refs, id;
    Document *root;
    struct Doc *parent;
    Byte readonly;
} Doc;
struct Document {
    Doc handle;
    u32 count, remaining, room;
    Byte busy;
    Stream *file;
    // One place per entry, grown together by doc_room.
    Byte *opened;
    Stream **streams;
    CfbItem *items;
};
typedef struct { Stream stream; Doc *doc; } DocCursor;

static void doc_lock(Document *d) {
    while (__atomic_test_and_set(&d->busy, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void doc_unlock(Document *d) { __atomic_clear(&d->busy, __ATOMIC_RELEASE); }
static int doc_grow(void **list, u32 used, u32 room, u32 size) {
    void *larger = allocate((size_t)room * size);
    if (!larger) return 0;
    if (used) __builtin_memcpy(larger, *list, (size_t)used * size);
    drop(*list);
    *list = larger;
    return 1;
}
// Make a place for one more entry.
static u32 doc_room(Document *d) {
    if (d->count < d->room) return 0;
    if (d->count >= CFB_ENTRY_LIMIT) return MEDIUM_FULL;
    u32 room = d->room ? d->room * 2 : 32;
    if (!doc_grow((void **)&d->opened, d->count, room, sizeof *d->opened) ||
        !doc_grow((void **)&d->streams, d->count, room, sizeof *d->streams) ||
        !doc_grow((void **)&d->items, d->count, room, sizeof *d->items)) return NO_MEMORY;
    d->room = room;
    return 0;
}
static void doc_free(Document *d) {
    drop(d->opened);
    drop(d->streams);
    drop(d->items);
    drop(d);
}
static u32 __stdcall doc_add(Doc *d) {
    return __atomic_add_fetch(&d->refs, 1, __ATOMIC_RELAXED);
}
static u32 __stdcall doc_query(Doc *d, const void *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    u32 id[4];
    __builtin_memcpy(id, iid, sizeof id);
    if ((id[0] && id[0] != 11) || id[1] || id[2] != 0xc0 || id[3] != 0x46000000)
        return NO_INTERFACE;
    doc_add(d);
    *out = d;
    return 0;
}

static u32 __stdcall doc_commit(Doc *handle, u32 flags) {
    Document *d = handle->root;
    if (flags & ~1u) return 0x800300ff;
    doc_lock(d);
    // Only private backing streams are locked. Never call foreign COM
    // methods while the document or any of its blocks are locked.
    for (u32 i = 0; i < d->count; ++i) {
        if (!d->streams[i]) continue;
        Block *b = d->streams[i]->block;
        lock(b);
        d->items[i].data = b->bytes;
        d->items[i].size = b->size;
    }
    Byte *bytes = NULL;
    u32 size = 0;
    u32 hr = cfb_encode(d->items, d->count, &bytes, &size);
    for (u32 i = 0; i < d->count; ++i) {
        d->items[i].data = NULL;
        if (d->streams[i]) unlock(d->streams[i]->block);
    }
    if (!hr) hr = disk_seek(d->file, 0, 0, NULL);
    if (!hr) hr = disk_write(d->file, bytes, size, NULL);
    if (!hr) hr = disk_resize(d->file, size);
    if (!hr) hr = disk_commit(d->file, 0);
    free(bytes);
    doc_unlock(d);
    return hr;
}
static u32 __stdcall doc_release(Doc *d) {
    u32 n = __atomic_sub_fetch(&d->refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    Document *root = d->root;
    if (d->parent) {
        Doc *parent = d->parent;
        doc_lock(root);
        root->opened[d->id - 1] = 0;
        doc_unlock(root);
        drop(d);
        doc_release(parent);
    } else {
        doc_commit(d, 0);
        for (u32 i = 0; i < root->count; ++i)
            if (root->streams[i]) release(root->streams[i]);
        disk_release(root->file);
        doc_free(root);
    }
    return n;
}
static u32 __stdcall cursor_release(Stream *s) {
    Doc *d = ((DocCursor *)s)->doc;
    u32 n = release(s);
    if (!n) doc_release(d);
    return n;
}
static u32 __stdcall cursor_commit(Stream *s, u32 flags) {
    return doc_commit(((DocCursor *)s)->doc, flags);
}
static u32 doc_cursor(Doc *d, Stream *base, const Methods *ops, Stream **out) {
    DocCursor *c = allocate(sizeof *c);
    if (!c) return NO_MEMORY;
    Block *b = base->block;
    lock(b);
    ++b->streams;
    c->stream = (Stream){ops, b, base->cursor, 1};
    unlock(b);
    c->doc = d;
    doc_add(d);
    *out = &c->stream;
    return 0;
}
static u32 __stdcall cursor_clone(Stream *s, Stream **out) {
    if (!out) return BAD_POINTER;
    *out = NULL;
    return doc_cursor(((DocCursor *)s)->doc, s, s->methods, out);
}
static u32 __stdcall cursor_stat(Stream *s, Stat *out, u32 flags) {
    u32 hr = stat_stream(s, out, flags);
    if (!hr) out->mode = s->methods == &cursor_methods ? 0x12 : 0x10;
    return hr;
}
static u32 __stdcall readonly_write(Stream *s, const void *p, u32 n, u32 *done) {
    (void)s; (void)p; (void)n;
    if (done) *done = 0;
    return 0x80030005;
}
static u32 __stdcall readonly_resize(Stream *s, U64 n) {
    (void)s; (void)n;
    return 0x80030005;
}
// A distinct table also keeps read-only destinations out of CopyTo's
// same-block fast path, which writes directly to the shared byte buffer.
static const Methods readonly_cursor = {
    query, add, cursor_release, read_stream, readonly_write, seek, readonly_resize, copy_to,
    cursor_commit, revert, unsupported_region, unsupported_region, cursor_stat, cursor_clone
};
static const Methods cursor_methods = {
    query, add, cursor_release, read_stream, write_stream, seek, set_size, copy_to,
    cursor_commit, revert, unsupported_region, unsupported_region, cursor_stat, cursor_clone
};

static int same_name(const u16 *a, const u16 *b) {
    for (; *a && *b; ++a, ++b)
        if (wxe_uppercase(*a) != wxe_uppercase(*b)) return 0;
    return *a == *b;
}
static u32 doc_name_length(const u16 *name) {
    if (!name) return 0;
    u32 len = 0;
    while (name[len]) {
        u16 ch = name[len++];
        if (len > 31 || ch == '/' || ch == 92 || ch == ':' || ch == '!') return 0;
    }
    return len;
}
// Directory IDs are stable for the document lifetime. ID zero is the root.
static u32 doc_find(Doc *handle, const u16 *name) {
    Document *d = handle->root;
    for (u32 i = 0; i < d->count; ++i)
        if (d->items[i].parent == handle->id && same_name(name, d->items[i].name))
            return i;
    return d->count;
}
static u32 __stdcall doc_open(Doc *handle, const u16 *name, void *reserved, u32 mode, u32 r2, Stream **out) {
    if (!out) return BAD_POINTER;
    *out = NULL;
    if (reserved || r2) return 0x80030057;
    if (!doc_name_length(name)) return 0x800300fc;
    if (mode != 0x10 && mode != 0x12) return 0x800300ff;
    if (handle->readonly && mode != 0x10) return 0x80030005;
    Document *d = handle->root;
    doc_lock(d);
    u32 hr = 0x80030002;
    u32 i = doc_find(handle, name);
    if (i < d->count && d->streams[i]) {
        Stream *base = d->streams[i];
        lock(base->block);
        int busy = base->block->streams > 1;
        unlock(base->block);
        hr = busy ? 0x80030005 : doc_cursor(handle, base,
            mode == 0x10 ? &readonly_cursor : &cursor_methods, out);
    }
    doc_unlock(d);
    return hr;
}
static u32 __stdcall doc_create(Doc *handle, const u16 *name, u32 mode, u32 r1, u32 r2, Stream **out) {
    if (!out) return BAD_POINTER;
    *out = NULL;
    if (r1 || r2) return 0x80030057;
    u32 len = doc_name_length(name);
    if (!len) return 0x800300fc;
    if ((mode & ~0x1000u) != 0x12) return 0x800300ff;
    Document *d = handle->root;
    doc_lock(d);
    u32 i = doc_find(handle, name);
    u32 hr = 0;
    if (handle->readonly) hr = 0x80030005;
    else if (i == d->count) hr = doc_room(d);
    else if (!(mode & 0x1000) || !d->streams[i]) hr = 0x80030050;
    else {
        Block *b = d->streams[i]->block;
        lock(b);
        if (b->streams > 1) hr = 0x80030005; // STG_E_ACCESSDENIED
        unlock(b);
    }
    if (!hr) {
        Stream *base = NULL;
        hr = CreateStreamOnHGlobal(NULL, 1, &base);
        if (!hr) hr = doc_cursor(handle, base, &cursor_methods, out);
        if (!hr) {
            if (i < d->count) release(d->streams[i]);
            else ++d->count;
            base->block->doc_remaining = &d->remaining;
            d->streams[i] = base;
            d->items[i].parent = handle->id;
            __builtin_memcpy(d->items[i].name, name, (len + 1) * sizeof(u16));
        } else if (base) release(base);
    }
    doc_unlock(d);
    return hr;
}

// Keep the stdcall stack balanced for unsupported IStorage methods.
#define DOC_UNSUPPORTED 0x80004001u
static u32 __stdcall doc_no1(Doc *d) { (void)d; return DOC_UNSUPPORTED; }
static u32 __stdcall doc_no2(Doc *d, u32 a) { (void)a; return doc_no1(d); }
static u32 __stdcall doc_no3(Doc *d, u32 a, u32 b) { (void)b; return doc_no2(d, a); }
static u32 __stdcall doc_no5(Doc *d, u32 a, u32 b, u32 c, u32 e) {
    (void)c; (void)e; return doc_no3(d, a, b);
}
// Each open storage retains its parent, including while a descendant
// cursor is alive. This also keeps exclusive access in force until close.
static u32 doc_child(Doc *parent, const u16 *name, u32 mode, int create, Doc **out) {
    u32 len = doc_name_length(name);
    if (!len) return 0x800300fc;
    if (mode != 0x12 && mode != (create ? 0x1012u : 0x10u)) return 0x800300ff;
    if (parent->readonly && mode != 0x10) return 0x80030005;
    Document *d = parent->root;
    doc_lock(d);
    u32 i = doc_find(parent, name), hr = 0;
    if (i == d->count) {
        if (!create) hr = 0x80030002;
        else hr = doc_room(d);
    } else if (!d->items[i].storage) hr = create ? 0x80030050 : 0x80030002;
    else if (d->opened[i]) hr = 0x80030005;
    else if (create) hr = 0x80030050; // Replacing an entire subtree is unsupported.
    if (!hr) {
        Doc *child = allocate(sizeof *child);
        if (!child) hr = NO_MEMORY;
        else {
            if (create) {
                d->items[i].storage = 1;
                d->items[i].parent = parent->id;
                __builtin_memcpy(d->items[i].name, name, (len + 1) * sizeof(u16));
                ++d->count;
            }
            d->opened[i] = 1;
            doc_add(parent);
            *child = (Doc){parent->vt, 1, i + 1, d, parent, mode == 0x10};
            *out = child;
        }
    }
    doc_unlock(d);
    return hr;
}
static u32 __stdcall doc_create_storage(Doc *d, const u16 *name, u32 mode, u32 r1, u32 r2, Doc **out) {
    if (!out) return BAD_POINTER;
    *out = NULL;
    if (r1 || r2) return 0x80030057;
    return doc_child(d, name, mode, 1, out);
}
static u32 __stdcall doc_open_storage(Doc *d, const u16 *name, Doc *priority, u32 mode,
                                     void *exclude, u32 reserved, Doc **out) {
    if (!out) return BAD_POINTER;
    *out = NULL;
    if (reserved) return 0x80030057;
    if (priority || exclude) return DOC_UNSUPPORTED;
    return doc_child(d, name, mode, 0, out);
}
static void *const doc_methods[] = {
    doc_query, doc_add, doc_release, doc_create, doc_open, doc_create_storage, doc_open_storage,
    doc_no5, doc_no5, doc_commit, doc_no1, doc_no5, doc_no2, doc_no3,
    doc_no5, doc_no2, doc_no3, doc_no3
};
u32 WIN(StgCreateDocfile, 16) StgCreateDocfile(const u16 *path, u32 mode, u32 reserved, Doc **out) {
    if (!out) return BAD_POINTER;
    *out = NULL;
    if (reserved) return 0x80030057;
    if (!path || !*path) return 0x800300fc;
    // The backing handle stays open while a child storage or cursor retains the root.
    const u32 delete_on_release = 0x04000000u;
    u32 attrs = (mode & delete_on_release) ? 0x04000000u : 0; // FILE_FLAG_DELETE_ON_CLOSE
    mode &= ~delete_on_release;
    if ((mode & ~0x1000u) != 0x12) return 0x800300ff;
    Document *d = allocate(sizeof *d);
    if (!d) return NO_MEMORY;
    d->handle = (Doc){doc_methods, 1, 0, d, NULL, 0};
    d->remaining = CFB_PAYLOAD_LIMIT;
    u32 hr = SHCreateStreamOnFileEx(path, mode, attrs, 1, NULL, &d->file);
    if (!hr) hr = doc_commit(&d->handle, 0);
    if (hr) {
        if (d->file) disk_release(d->file);
        doc_free(d);
        return hr;
    }
    *out = &d->handle;
    return 0;
}
