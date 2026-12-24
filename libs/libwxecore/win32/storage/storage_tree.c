// SPDX-License-Identifier: MIT
// The elements of a compound file in memory.
#include "storage.h"

u16 wxe_uppercase(u16);

u32 stg_name_length(const u16 *name) {
    u32 n = 0;
    if (!name) return 0;
    for (; name[n]; ++n)
        if (n >= STG_NAME - 1 || name[n] == '/' || name[n] == '\\' || name[n] == ':' || name[n] == '!') return 0;
    return n;
}
// The order of the directory: shorter names first, then by capital letters.
int stg_order(const u16 *a, const u16 *b) {
    u32 m = 0, n = 0;
    while (a[m]) ++m;
    while (b[n]) ++n;
    if (m != n) return m < n ? -1 : 1;
    for (u32 i = 0; i < n; ++i) {
        u16 x = wxe_uppercase(a[i]), y = wxe_uppercase(b[i]);
        if (x != y) return x < y ? -1 : 1;
    }
    return 0;
}
StgNode *stg_node(u8 kind, const u16 *name) {
    StgNode *n = stg_alloc(sizeof *n);
    if (!n) return NULL;
    n->kind = kind;
    n->refs = 1;
    for (u32 i = 0; name && name[i] && i < STG_NAME - 1; ++i) n->name[i] = name[i];
    return n;
}
static void bytes_release(StgBytes *b) {
    if (b && !--b->refs) stg_free(b);
}
void stg_clear_children(StgNode *n) {
    while (n->children) {
        StgNode *c = n->children;
        n->children = c->next;
        c->next = c->parent = NULL;
        c->gone = 1;
        stg_node_release(c);
    }
}
// Open objects may keep a node after its removal. Its children go with it.
void stg_node_release(StgNode *n) {
    if (!n) return;
    if (n->gone) stg_clear_children(n);
    if (--n->refs) return;
    stg_clear_children(n);
    bytes_release(n->data);
    stg_free(n);
}
void stg_append(StgNode *parent, StgNode *child) {
    child->parent = parent;
    child->next = parent->children;
    parent->children = child;
}
void stg_insert(StgNode *parent, StgNode *child) {
    StgNode **at = &parent->children;
    while (*at && stg_order((*at)->name, child->name) < 0) at = &(*at)->next;
    child->parent = parent;
    child->next = *at;
    *at = child;
}
void stg_detach(StgNode *n) {
    if (!n->parent) return;
    StgNode **at = &n->parent->children;
    while (*at != n) at = &(*at)->next;
    *at = n->next;
    n->next = n->parent = NULL;
}
StgNode *stg_find(StgNode *parent, const u16 *name) {
    for (StgNode *n = parent->children; n; n = n->next)
        if (!stg_order(n->name, name)) return n;
    return NULL;
}
// The nesting is limited when elements are created and read.
u32 stg_copy_children(StgFile *file, StgNode *from, StgNode *to) {
    StgNode **tail = &to->children;
    for (StgNode *n = from->children; n; n = n->next) {
        u32 hr = n->kind == STG_STREAM ? stg_load(file, n) : 0;
        if (hr) return hr;
        StgNode *c = stg_node(n->kind, n->name);
        if (!c) return STG_E_NOMEM;
        __builtin_memcpy(c->clsid, n->clsid, 16);
        c->state = n->state;
        c->created = n->created;
        c->modified = n->modified;
        c->size = n->size;
        c->data = n->data;
        if (c->data) ++c->data->refs;
        c->parent = to;
        *tail = c;
        tail = &c->next;
        if ((hr = stg_copy_children(file, n, c))) return hr;
    }
    return 0;
}
static u32 own_bytes(StgNode *n, size_t room) {
    StgBytes *b = stg_alloc(sizeof *b + room);
    if (!b) return STG_E_FULL;
    b->refs = 1;
    b->room = room;
    if (n->data) {
        size_t keep = n->size < n->data->room ? (size_t)n->size : n->data->room;
        __builtin_memcpy(b->bytes, n->data->bytes, keep < room ? keep : room);
        bytes_release(n->data);
    }
    n->data = b;
    return 0;
}
u32 stg_unique(StgNode *n) {
    return n->data && n->data->refs > 1 ? own_bytes(n, n->data->room) : 0;
}
u32 stg_resize(StgNode *n, u64 size) {
    if (size > 0x7ff00000) return STG_E_FULL;
    u32 hr = 0;
    size_t room = n->data ? n->data->room : 0;
    if (size > room) {
        size_t grown = room + room / 2;
        hr = own_bytes(n, size > grown ? (size_t)(size + 63) & ~(size_t)63 : grown);
    } else hr = stg_unique(n);
    if (hr) return hr;
    if (size > n->size) __builtin_memset(n->data->bytes + n->size, 0, (size_t)(size - n->size));
    n->size = size;
    return 0;
}
