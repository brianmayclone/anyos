// SPDX-License-Identifier: MIT
// SAXAttributes: the attributes of an element, or a list that the program fills.
#include "sax.h"

#define FROM_MX(p) ((Attributes *)((char *)(p) - offsetof(Attributes, mx)))

static u16 *keep(const u16 *s, u32 n) {
    u16 *copy = malloc(2 * (size_t)(n + 1));
    if (!copy) return NULL;
    for (u32 i = 0; i < n; ++i) copy[i] = s[i];
    copy[n] = 0;
    return copy;
}
static void drop_attribute(Attribute *a) {
    for (XmlSlice *s = &a->uri; s <= &a->value; ++s) free((void *)s->p);
}
static u32 API at_query(Attributes *a, const void *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (sax_same(iid, &sax_unknown_id) || sax_same(iid, &sax_attributes_id)) *out = &a->sax;
    else if (a->owned && (sax_same(iid, &sax_mx_attributes_id) || sax_same(iid, &sax_dispatch_id))) *out = &a->mx;
    else return NO_INTERFACE;
    __atomic_add_fetch(&a->refs, 1, __ATOMIC_RELAXED);
    return 0;
}
static u32 API at_add(Attributes *a) { return __atomic_add_fetch(&a->refs, 1, __ATOMIC_RELAXED); }
u32 API sax_attributes_release(Attributes *a) {
    u32 refs = __atomic_sub_fetch(&a->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        for (u32 i = 0; a->owned && i < a->count; ++i) drop_attribute(a->list + i);
        free(a->list);
        free(a);
    }
    return refs;
}
static u32 give(const Attribute *a, unsigned part, const u16 **out, int *n) {
    if (!out || !n) return POINTER;
    *out = NULL;
    *n = 0;
    if (!a) return BAD_ARG;
    const XmlSlice *s = &a->uri + part;
    *out = s->p ? s->p : sax_empty;
    *n = (int)s->len;
    return 0;
}
static const Attribute *at_index(const Attributes *a, int i) { return i >= 0 && (u32)i < a->count ? a->list + i : NULL; }
static const Attribute *at_name(const Attributes *a, const u16 *uri, int un, const u16 *local, int ln) {
    for (u32 i = 0; i < a->count; ++i)
        if (xml_equal(a->list[i].uri, (XmlSlice){uri, (u32)un}) && xml_equal(a->list[i].local, (XmlSlice){local, (u32)ln}))
            return a->list + i;
    return NULL;
}
static const Attribute *at_qname(const Attributes *a, const u16 *name, int n) {
    for (u32 i = 0; i < a->count; ++i)
        if (xml_equal(a->list[i].qname, (XmlSlice){name, (u32)n})) return a->list + i;
    return NULL;
}
static u32 API at_length(Attributes *a, int *n) {
    if (!n) return POINTER;
    *n = (int)a->count;
    return 0;
}
static u32 API at_uri(Attributes *a, int i, const u16 **s, int *n) { return give(at_index(a, i), 0, s, n); }
static u32 API at_local(Attributes *a, int i, const u16 **s, int *n) { return give(at_index(a, i), 1, s, n); }
static u32 API at_qualified(Attributes *a, int i, const u16 **s, int *n) { return give(at_index(a, i), 2, s, n); }
static u32 API at_type(Attributes *a, int i, const u16 **s, int *n) { return give(at_index(a, i), 3, s, n); }
static u32 API at_value(Attributes *a, int i, const u16 **s, int *n) { return give(at_index(a, i), 4, s, n); }
static u32 API at_all(Attributes *a, int i, const u16 **u, int *un, const u16 **l, int *ln, const u16 **q, int *qn) {
    TRY(at_uri(a, i, u, un));
    TRY(at_local(a, i, l, ln));
    return at_qualified(a, i, q, qn);
}
static u32 found(const Attributes *a, const Attribute *at, int *out) {
    if (!out) return POINTER;
    *out = at ? (int)(at - a->list) : -1;
    return at ? 0 : BAD_ARG;
}
static u32 API at_find(Attributes *a, const u16 *u, int un, const u16 *l, int ln, int *out) {
    return u && l ? found(a, at_name(a, u, un, l, ln), out) : POINTER;
}
static u32 API at_findq(Attributes *a, const u16 *q, int n, int *out) {
    return q ? found(a, at_qname(a, q, n), out) : POINTER;
}
static u32 API at_type_name(Attributes *a, const u16 *u, int un, const u16 *l, int ln, const u16 **s, int *n) {
    return u && l ? give(at_name(a, u, un, l, ln), 3, s, n) : POINTER;
}
static u32 API at_type_qname(Attributes *a, const u16 *q, int qn, const u16 **s, int *n) {
    return q ? give(at_qname(a, q, qn), 3, s, n) : POINTER;
}
static u32 API at_value_name(Attributes *a, const u16 *u, int un, const u16 *l, int ln, const u16 **s, int *n) {
    return u && l ? give(at_name(a, u, un, l, ln), 4, s, n) : POINTER;
}
static u32 API at_value_qname(Attributes *a, const u16 *q, int qn, const u16 **s, int *n) {
    return q ? give(at_qname(a, q, qn), 4, s, n) : POINTER;
}
static const void *const sax_attributes[] = {
    at_query, at_add, sax_attributes_release, at_length, at_uri, at_local, at_qualified, at_all, at_find, at_findq,
    at_type, at_type_name, at_type_qname, at_value, at_value_name, at_value_qname
};

static u32 API mx_query(void *p, const void *iid, void **out) { return at_query(FROM_MX(p), iid, out); }
static u32 API mx_add(void *p) { return at_add(FROM_MX(p)); }
static u32 API mx_release(void *p) { return sax_attributes_release(FROM_MX(p)); }
static u32 set_part(Attribute *a, unsigned part, const u16 *s, u32 n) {
    u16 *copy = keep(s, n);
    if (!copy) return NOMEM;
    XmlSlice *slot = &a->uri + part;
    free((void *)slot->p);
    *slot = (XmlSlice){copy, n};
    return 0;
}
int sax_attributes_grow(Attributes *a) {
    if (a->count < a->room) return 1;
    u32 room = a->room ? 2 * a->room : 8;
    Attribute *list = realloc(a->list, room * sizeof *list);
    if (!list) return 0;
    a->list = list;
    a->room = room;
    return 1;
}
static u32 append_attribute(Attributes *a, const XmlSlice parts[5]) {
    if (!sax_attributes_grow(a)) return NOMEM;
    Attribute *at = a->list + a->count;
    *at = (Attribute){0};
    for (unsigned i = 0; i < 5; ++i)
        if (set_part(at, i, parts[i].p, parts[i].len)) {
            drop_attribute(at);
            return NOMEM;
        }
    ++a->count;
    return 0;
}
static XmlSlice bstr(const u16 *s) { return (XmlSlice){s, SysStringLen(s)}; }
static u32 API mx_append(void *p, u16 *u, u16 *l, u16 *q, u16 *t, u16 *v) {
    return append_attribute(FROM_MX(p), (XmlSlice[]){bstr(u), bstr(l), bstr(q), bstr(t), bstr(v)});
}
static u32 other_attributes(const Variant *v, void **out) {
    if (v->type == (VT_BYREF | VT_VARIANT) && v->object) v = v->object;
    if ((v->type != VT_UNKNOWN && v->type != VT_DISPATCH) || !v->object) return BAD_ARG;
    return ((Unknown *)v->object)->vt->query(v->object, &sax_attributes_id, out);
}
static u32 copy_attribute(Attributes *a, void *from, int i) {
    XmlSlice parts[5];
    static const u8 slots[5] = {4, 5, 6, 10, 13};
    for (unsigned k = 0; k < 5; ++k) {
        const u16 *s;
        int n;
        TRY(CALL(from, slots[k], (void *, int, const u16 **, int *), i, &s, &n));
        parts[k] = (XmlSlice){s, (u32)n};
    }
    return append_attribute(a, parts);
}
static u32 API mx_append_from(void *p, Variant other, int i) {
    void *from;
    TRY(other_attributes(&other, &from));
    u32 hr = copy_attribute(FROM_MX(p), from, i);
    sax_drop(from);
    return hr;
}
static u32 API mx_clear(void *p) {
    Attributes *a = FROM_MX(p);
    while (a->count) drop_attribute(a->list + --a->count);
    return 0;
}
static u32 API mx_remove(void *p, int i) {
    Attributes *a = FROM_MX(p);
    if (!at_index(a, i)) return BAD_ARG;
    drop_attribute(a->list + i);
    for (u32 k = (u32)i + 1; k < a->count; ++k) a->list[k - 1] = a->list[k];
    --a->count;
    return 0;
}
static u32 mx_part(void *p, int i, unsigned part, const u16 *s) {
    Attributes *a = FROM_MX(p);
    return at_index(a, i) ? set_part(a->list + i, part, s, SysStringLen(s)) : BAD_ARG;
}
static u32 API mx_set_uri(void *p, int i, u16 *s) { return mx_part(p, i, 0, s); }
static u32 API mx_set_local(void *p, int i, u16 *s) { return mx_part(p, i, 1, s); }
static u32 API mx_set_qname(void *p, int i, u16 *s) { return mx_part(p, i, 2, s); }
static u32 API mx_set_type(void *p, int i, u16 *s) { return mx_part(p, i, 3, s); }
static u32 API mx_set_value(void *p, int i, u16 *s) { return mx_part(p, i, 4, s); }
static u32 API mx_set(void *p, int i, u16 *u, u16 *l, u16 *q, u16 *t, u16 *v) {
    const u16 *parts[5] = {u, l, q, t, v};
    for (unsigned k = 0; k < 5; ++k) TRY(mx_part(p, i, k, parts[k]));
    return 0;
}
static u32 API mx_set_all(void *p, Variant other) {
    void *from;
    int n = 0;
    TRY(other_attributes(&other, &from));
    u32 hr = 0;
    if (from != (void *)&FROM_MX(p)->sax) {
        hr = CALL(from, 3, (void *, int *), &n);
        if (!(hr >> 31)) mx_clear(p);
        for (int i = 0; i < n && !(hr >> 31); ++i) hr = copy_attribute(FROM_MX(p), from, i);
    }
    sax_drop(from);
    return hr;
}
static const void *const mx_attributes[] = {
    mx_query, mx_add, mx_release, sax_type_info_count, sax_type_info, sax_names, sax_invoke,
    mx_append, mx_append_from, mx_clear, mx_remove, mx_set, mx_set_all, mx_set_local, mx_set_qname,
    mx_set_type, mx_set_uri, mx_set_value
};
Attributes *sax_attributes_new(int owned) {
    Attributes *a = malloc(sizeof *a);
    if (a) *a = (Attributes){.sax = sax_attributes, .mx = mx_attributes, .refs = 1, .owned = owned};
    return a;
}
