// SPDX-License-Identifier: MIT
// IDWriteTypography, a list of OpenType features, and the text ranges of a
// layout that use one. The native font service has no OpenType layout, so
// measurement and drawing use the default glyphs. DirectWrite does the same
// with a feature that the font does not have.
typedef struct { uint32_t tag, value; } DwFeature;
typedef struct {
    Object base;
    DwFeature *features;
    unsigned count, room;
} DwTypography;
typedef struct DwStyled { // sorted, without overlaps
    struct DwStyled *next;
    unsigned first, end;
    Object *typography;
} DwStyled;

static const void *const dw_typography_methods[6];
static Hr dw_create_typography(Object *factory, Object **out) {
    (void)factory;
    if (!out) return POINTER;
    *out = create(NULL, dw_typography_methods, sizeof(DwTypography));
    return *out ? 0 : NO_MEMORY;
}
static Hr dw_typography_query(Object *o, const Guid *iid, void **out) {
    static const Guid id = {0x55f1112b,0x1dc2,0x4b3c,{0x95,0x41,0xf4,0x68,0x94,0xed,0x85,0xb6}};
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (!same(iid, &unknown) && !same(iid, &id)) return NO_INTERFACE;
    retain(o);
    *out = o;
    return 0;
}
static unsigned dw_typography_release(DwTypography *t) {
    unsigned left = __atomic_sub_fetch(&t->base.refs, 1, __ATOMIC_ACQ_REL);
    if (left) return left;
    if (t->features) HeapFree(GetProcessHeap(), 0, t->features);
    HeapFree(GetProcessHeap(), 0, t);
    return 0;
}
static Hr dw_add_feature(DwTypography *t, DwFeature feature) {
    if (t->count == t->room) {
        unsigned room = t->room ? t->room * 2 : 4;
        if (room > 1u << 20) return NO_MEMORY;
        DwFeature *grown = HeapAlloc(GetProcessHeap(), 0, room * sizeof *grown);
        if (!grown) return NO_MEMORY;
        for (unsigned i = 0; i < t->count; i++) grown[i] = t->features[i];
        if (t->features) HeapFree(GetProcessHeap(), 0, t->features);
        t->features = grown;
        t->room = room;
    }
    t->features[t->count++] = feature;
    return 0;
}
static unsigned dw_feature_count(DwTypography *t) { return t->count; }
static Hr dw_get_feature(DwTypography *t, unsigned index, DwFeature *out) {
    if (!out) return POINTER;
    if (index >= t->count) return BAD_ARG;
    *out = t->features[index];
    return 0;
}
static const void *const dw_typography_methods[] = {
    dw_typography_query, retain, dw_typography_release, dw_add_feature, dw_feature_count, dw_get_feature
};

static void dw_free_styled(DwStyled *s) {
    ((unsigned (*)(Object *))s->typography->methods[2])(s->typography);
    HeapFree(GetProcessHeap(), 0, s);
}
static void dw_free_styles(DwStyled *s) {
    while (s) {
        DwStyled *next = s->next;
        dw_free_styled(s);
        s = next;
    }
}
static DwStyled *dw_new_styled(unsigned first, unsigned end, Object *typography) {
    DwStyled *s = HeapAlloc(GetProcessHeap(), 0, sizeof *s);
    if (!s) return NULL;
    ((unsigned (*)(Object *))typography->methods[1])(typography);
    *s = (DwStyled){NULL, first, end, typography};
    return s;
}
static Hr dw_set_typography(DwFormat *l, Object *typography, DwRange range) {
    unsigned first = range.first;
    unsigned end = range.length > UINT32_MAX - first ? UINT32_MAX : first + range.length;
    if (first == end) return 0;
    DwStyled **at = &l->styles, *rest = NULL, *added = NULL;
    while (*at && (*at)->end <= first) at = &(*at)->next;
    // Allocate everything first, so a failure leaves the layout unchanged.
    if (*at && (*at)->first < first && (*at)->end > end &&
        !(rest = dw_new_styled(end, (*at)->end, (*at)->typography))) return NO_MEMORY;
    if (typography && !(added = dw_new_styled(first, end, typography))) {
        if (rest) dw_free_styled(rest);
        return NO_MEMORY;
    }
    if (rest) {
        rest->next = (*at)->next;
        (*at)->next = rest;
    }
    if (*at && (*at)->first < first) {
        (*at)->end = first;
        at = &(*at)->next;
    }
    while (*at && (*at)->end <= end) {
        DwStyled *old = *at;
        *at = old->next;
        dw_free_styled(old);
    }
    if (*at && (*at)->first < end) (*at)->first = end;
    if (added) {
        added->next = *at;
        *at = added;
    }
    return 0;
}
static Hr dw_get_typography(DwFormat *l, unsigned pos, Object **out, DwRange *range) {
    if (!out) return POINTER;
    *out = NULL;
    unsigned first = 0, end = UINT32_MAX;
    for (DwStyled *s = l->styles; s; s = s->next) {
        if (pos < s->first) { end = s->first; break; }
        if (pos < s->end) {
            first = s->first;
            end = s->end;
            ((unsigned (*)(Object *))s->typography->methods[1])(s->typography);
            *out = s->typography;
            break;
        }
        first = s->end;
    }
    if (range) *range = (DwRange){first, end - first};
    return 0;
}
