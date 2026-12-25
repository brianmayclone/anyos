// SPDX-License-Identifier: MIT
#include "object.h"
__declspec(dllimport) void *GetProcessHeap(void);
__declspec(dllimport) void *HeapAlloc(void *, u32, size_t);
__declspec(dllimport) int HeapFree(void *, u32, void *);
void *CoTaskMemAlloc(size_t);
u32 WindowsCreateString(const u16 *, u32, void **);

static const RtId unknown = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
static const RtId inspectable = {0xaf86e2e0, 0xb12d, 0x4c6a, {0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90}};
static const RtId agile = {0x94ea2b94, 0xe9cc, 0x49e0, {0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}};

int rt_same(const RtId *a, const RtId *b) {
    const u32 *x = (const u32 *)a, *y = (const u32 *)b;
    return x[0] == y[0] && x[1] == y[1] && x[2] == y[2] && x[3] == y[3];
}
u32 rt_query(RtFace *f, const RtId *id, void **out) {
    if (!id || !out) return RT_POINTER;
    *out = NULL;
    RtObject *o = f->owner;
    u32 at = 0;
    if (!rt_same(id, &unknown) && !rt_same(id, &inspectable) && !rt_same(id, &agile)) {
        while (at < o->type->count && !rt_same(id, o->type->faces[at].id)) ++at;
        if (at == o->type->count) return RT_NO_INTERFACE;
    }
    rt_retain(f);
    *out = &o->face[at];
    return 0;
}
u32 rt_retain(RtFace *f) { return __atomic_add_fetch(&f->owner->refs, 1, __ATOMIC_RELAXED); }
u32 rt_release(RtFace *f) {
    RtObject *o = f->owner;
    u32 left = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (!left) {
        if (o->type->drop) o->type->drop(o);
        HeapFree(GetProcessHeap(), 0, o);
    }
    return left;
}
u32 rt_interfaces(RtFace *f, u32 *count, RtId **out) {
    if (!count || !out) return RT_POINTER;
    const RtClass *type = f->owner->type;
    *count = 0;
    *out = CoTaskMemAlloc(type->count * sizeof **out);
    if (!*out) return RT_MEMORY;
    for (u32 i = 0; i < type->count; ++i) (*out)[i] = *type->faces[i].id;
    *count = type->count;
    return 0;
}
u32 rt_class_name(RtFace *f, void **out) {
    if (!out) return RT_POINTER;
    const u16 *name = f->owner->type->name;
    u32 n = 0;
    while (name[n]) ++n;
    return WindowsCreateString(name, n, out);
}
u32 rt_trust(RtFace *f, u32 *out) {
    (void)f;
    if (!out) return RT_POINTER;
    *out = 0; // BaseTrust
    return 0;
}
RtObject *rt_new(const RtClass *type) {
    RtObject *o = HeapAlloc(GetProcessHeap(), 8, type->size);
    if (!o) return NULL;
    o->type = type;
    o->refs = 1;
    for (u32 i = 0; i < type->count; ++i) o->face[i] = (RtFace){type->faces[i].methods, o};
    return o;
}
u32 rt_ask(void *object, const RtId *id, void **out) {
    *out = NULL;
    if (!object) return RT_POINTER;
    return ((u32 (*)(void *, const RtId *, void **))(**(void *const *const **)object))(object, id, out);
}
void rt_keep(void *object) {
    if (object) ((u32 (*)(void *))(*(void *const *const *)object)[1])(object);
}
void rt_drop(void *object) {
    if (object) ((u32 (*)(void *))(*(void *const *const *)object)[2])(object);
}
u32 rt_give(RtObject *o, void **out) {
    *out = o ? &o->face[0] : NULL;
    return o ? 0 : RT_MEMORY;
}
