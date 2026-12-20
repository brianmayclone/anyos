// SPDX-License-Identifier: MIT
// Process-local, single-use MSHLFLAGS_NORMAL transfers. Stream contents
// identify a retained reference and are never interpreted as addresses.
#pragma once
__declspec(dllimport) u32 CoCreateGuid(void *);
typedef struct {
    Object inner;
    Object *outer;
    void *const *marshal;
    u32 refs;
} FreeMarshaler;
static const Guid fm_unknown = {{[8] = 0xc0, [15] = 0x46}};
static const Guid fm_marshal = {{3, [8] = 0xc0, [15] = 0x46}};
static const Guid fm_class = {{0x3a, 3, [8] = 0xc0, [15] = 0x46}};

static u32 fm_add(Object *self) {
    return __atomic_add_fetch(&((FreeMarshaler *)self)->refs, 1, __ATOMIC_RELAXED);
}
static u32 fm_release(Object *self) {
    u32 count = __atomic_sub_fetch(&((FreeMarshaler *)self)->refs, 1, __ATOMIC_ACQ_REL);
    if (!count) free(self);
    return count;
}
static u32 fm_query(Object *self, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    FreeMarshaler *fm = (FreeMarshaler *)self;
    if (equal_id(iid, &fm_unknown)) {
        *out = self;
        fm_add(self);
    } else if (equal_id(iid, &fm_marshal)) {
        *out = &fm->marshal;
        fm->outer->vt->add_ref(fm->outer);
    } else return 0x80004002;
    return 0;
}
static Object *fm_outer(void *self) {
    return ((FreeMarshaler *)((u8 *)self - offsetof(FreeMarshaler, marshal)))->outer;
}
static u32 fm_outer_query(void *self, const Guid *iid, void **out) {
    Object *outer = fm_outer(self);
    return outer->vt->query(outer, iid, out);
}
static u32 fm_outer_add(void *self) {
    Object *outer = fm_outer(self);
    return outer->vt->add_ref(outer);
}
static u32 fm_outer_release(void *self) {
    Object *outer = fm_outer(self);
    return outer->vt->release(outer);
}
static u32 fm_context(const Guid *iid, u32 context, void *reserved, u32 flags) {
    if (!iid || reserved) return INVALID_ARG;
    return context == 3 && !flags ? 0 : NOT_IMPL; // MSHCTX_INPROC
}
static u32 fm_unmarshal_class(void *self, const Guid *iid, void *obj, u32 context,
                              void *reserved, u32 flags, Guid *out) {
    (void)self; (void)obj;
    if (!out) return BAD_PTR;
    u32 hr = fm_context(iid, context, reserved, flags);
    if (!hr) *out = fm_class;
    return hr;
}
static u32 fm_size(void *self, const Guid *iid, void *obj, u32 context,
                   void *reserved, u32 flags, u32 *out) {
    (void)self; (void)obj;
    if (!out) return BAD_PTR;
    u32 hr = fm_context(iid, context, reserved, flags);
    *out = hr ? 0 : sizeof(Guid);
    return hr;
}
typedef struct Transfer Transfer;
struct Transfer { Transfer *next; Object *value; Guid key; };
static Transfer *transfers;
static Object *fm_take(const Guid *key) {
    enter();
    Transfer **at = &transfers;
    while (*at && !equal_id(&(*at)->key, key)) at = &(*at)->next;
    Transfer *entry = *at;
    if (entry) *at = entry->next;
    leave();
    if (!entry) return NULL;
    Object *value = entry->value;
    free(entry);
    return value;
}
typedef u32 (*StreamIO)(void *, void *, u32, u32 *);
static u32 fm_write(void *self, void *stream, const Guid *iid, Object *obj,
                    u32 context, void *reserved, u32 flags) {
    (void)self;
    if (!stream || !obj) return BAD_PTR;
    u32 hr = fm_context(iid, context, reserved, flags);
    if (hr) return hr;
    Guid key;
    hr = CoCreateGuid(&key);
    if (hr) return hr;
    Transfer *entry = malloc(sizeof(*entry));
    if (!entry) return 0x8007000e;
    void *value = NULL;
    hr = obj->vt->query(obj, iid, &value);
    if (hr || !value) {
        free(entry);
        return hr ? hr : 0x80004002;
    }
    entry->key = key;
    entry->value = value;
    enter();
    entry->next = transfers;
    transfers = entry;
    leave();
    u32 written = 0;
    hr = (*(StreamIO **)stream)[4](stream, &key, sizeof key, &written);
    if (hr || written != sizeof key) {
        Object *pending = fm_take(&key);
        if (pending) pending->vt->release(pending);
        return hr ? hr : 0x8003001d;
    }
    return 0;
}
static u32 fm_read(void *stream, const Guid *iid, void **out) {
    if (!stream) return BAD_PTR;
    Guid key;
    u32 count = 0;
    u32 hr = (*(StreamIO **)stream)[3](stream, &key, sizeof key, &count);
    if (hr >> 31) return hr;
    if (count != sizeof key) return 0x8003001e;
    Object *obj = fm_take(&key);
    if (!obj) return 0x800401fd;
    if (iid) hr = obj->vt->query(obj, iid, out);
    obj->vt->release(obj);
    return hr;
}
static u32 fm_unmarshal(void *self, void *stream, const Guid *iid, void **out) {
    (void)self;
    if (!out) return BAD_PTR;
    *out = NULL;
    return iid ? fm_read(stream, iid, out) : INVALID_ARG;
}
static u32 fm_revoke(void *self, void *stream) {
    (void)self;
    return fm_read(stream, NULL, NULL);
}
static u32 fm_disconnect(void *self, u32 reserved) {
    (void)self;
    return reserved ? INVALID_ARG : 0; // No remote proxies.
}
__declspec(dllexport) u32 CoCreateFreeThreadedMarshaler(Object *outer, Object **out) {
    static const Vtable inner = {fm_query, fm_add, fm_release, NULL};
    static void *const methods[] = {fm_outer_query, fm_outer_add, fm_outer_release,
        fm_unmarshal_class, fm_size, fm_write, fm_unmarshal, fm_revoke, fm_disconnect};
    if (!out) return BAD_PTR;
    *out = NULL;
    FreeMarshaler *fm = malloc(sizeof *fm);
    if (!fm) return 0x8007000e;
    fm->inner.vt = &inner;
    fm->outer = outer ? outer : &fm->inner;
    fm->marshal = methods;
    fm->refs = 1;
    *out = &fm->inner;
    return 0;
}
