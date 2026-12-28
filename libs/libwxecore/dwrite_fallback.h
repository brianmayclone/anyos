// SPDX-License-Identifier: MIT
// IDWriteFontFallback and IDWriteFontFallbackBuilder. A fallback is an ordered
// list of immutable rules; the system fallback is the single system rule.
static const Guid dw_builder_id = {0xfd882d06,0x8aba,0x4fb8,{0xb8,0x49,0x8b,0xe8,0xb7,0x3e,0x14,0xde}};
typedef struct { uint32_t first, last; } DwSpan;
typedef struct {
    unsigned refs, spans, names;
    int system;
    float scale;
    Object *collection;
    const DwSpan *span;
    const uint16_t *name, *locale, *base; // name: consecutive terminated strings
} DwRule;
typedef struct {
    Object base;
    unsigned count, room;
    DwRule **rule;
} DwRules; // the fallback and its builder share this layout
typedef struct {
    const DwRule *rule;
    unsigned name;
    int base;
    Object *font;
    float scale;
} DwChoice;
static const void *const dw_builder_methods[6];
static DwRule dw_system_rule = {1, 0, 0, 1, 1.f, NULL, NULL, NULL, NULL, NULL};
static DwRule *dw_system_rules[] = {&dw_system_rule};
static DwRules dw_fallback = {{dw_fallback_methods, 1, NULL}, 1, 1, dw_system_rules};

static void dw_com_drop(Object *o) { if (o) ((unsigned (*)(Object *))o->methods[2])(o); }
static unsigned dw_units(const uint16_t *s) {
    unsigned n = 0;
    while (s && s[n]) n++;
    return n;
}
static uint16_t dw_fold(uint16_t c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
static int dw_same_text(const uint16_t *a, const uint16_t *b) {
    while (*a && dw_fold(*a) == dw_fold(*b)) a++, b++;
    return dw_fold(*a) == dw_fold(*b);
}
// "ja" covers "ja-JP", but not the other way round.
static int dw_locale_covers(const uint16_t *rule, const uint16_t *text) {
    if (!rule || !*rule) return 1;
    if (!text) return 0;
    while (*rule && dw_fold(*rule) == dw_fold(*text)) rule++, text++;
    return !*rule && (!*text || *text == '-');
}
static unsigned dw_rules_release(DwRules *f) {
    unsigned left = __atomic_sub_fetch(&f->base.refs, 1, __ATOMIC_ACQ_REL);
    if (left) return left;
    for (unsigned i = 0; i < f->count; i++) {
        DwRule *r = f->rule[i];
        if (__atomic_sub_fetch(&r->refs, 1, __ATOMIC_ACQ_REL)) continue;
        dw_com_drop(r->collection);
        HeapFree(GetProcessHeap(), 0, r);
    }
    if (f->rule) HeapFree(GetProcessHeap(), 0, f->rule);
    HeapFree(GetProcessHeap(), 0, f);
    return 0;
}
static Hr dw_rules_room(DwRules *f, unsigned more) {
    if (more <= f->room - f->count) return 0;
    if (more > 0x100000 || f->count > 0x100000) return NO_MEMORY;
    unsigned room = (f->count + more) * 2;
    DwRule **grown = HeapAlloc(GetProcessHeap(), 0, room * sizeof *grown);
    if (!grown) return NO_MEMORY;
    for (unsigned i = 0; i < f->count; i++) grown[i] = f->rule[i];
    if (f->rule) HeapFree(GetProcessHeap(), 0, f->rule);
    f->rule = grown;
    f->room = room;
    return 0;
}
static Hr dw_rules_append(DwRules *to, const DwRules *from) {
    unsigned count = from->count; // both may be the same object
    Hr hr = dw_rules_room(to, count);
    for (unsigned i = 0; !hr && i < count; i++) {
        __atomic_add_fetch(&from->rule[i]->refs, 1, __ATOMIC_RELAXED);
        to->rule[to->count++] = from->rule[i];
    }
    return hr;
}
static const uint16_t *dw_store(uint16_t **at, const uint16_t *s) {
    uint16_t *start = *at;
    if (!s) return NULL;
    do *(*at)++ = *s; while (*s++);
    return start;
}
static Hr dw_add_mapping(DwRules *b, const DwSpan *spans, unsigned count, const uint16_t *const *names,
                         unsigned named, Object *collection, const uint16_t *locale,
                         const uint16_t *base, float scale) {
    if (!spans || !count || !names || !named || count > 0x10000 || named > 0x10000 ||
        !(scale >= 0) || !__builtin_isfinite(scale)) return BAD_ARG;
    size_t text = dw_units(locale) + dw_units(base) + 2;
    // A range whose end lies before its start covers nothing and is no error:
    // Office passes 1E030 to 1D08F among its Cyrillic ranges.
    for (unsigned i = 0; i < named; i++) {
        if (!names[i]) return BAD_ARG;
        text += dw_units(names[i]) + 1;
    }
    if (dw_rules_room(b, 1)) return NO_MEMORY;
    DwRule *r = HeapAlloc(GetProcessHeap(), 8, sizeof *r + count * sizeof *spans + text * 2);
    if (!r) return NO_MEMORY;
    DwSpan *span = (DwSpan *)(r + 1);
    uint16_t *at = (uint16_t *)(span + count);
    for (unsigned i = 0; i < count; i++) span[i] = spans[i];
    r->refs = 1;
    r->spans = count;
    r->names = named;
    r->scale = scale;
    r->span = span;
    r->name = at;
    for (unsigned i = 0; i < named; i++) dw_store(&at, names[i]);
    r->locale = dw_store(&at, locale);
    r->base = dw_store(&at, base);
    r->collection = collection;
    if (collection) ((unsigned (*)(Object *))collection->methods[1])(collection);
    b->rule[b->count++] = r;
    return 0;
}
static Hr dw_add_mappings(DwRules *b, DwRules *fallback) {
    if (!fallback) return BAD_ARG;
    if (fallback->base.methods != dw_fallback_methods) return dw_unsupported();
    return dw_rules_append(b, fallback);
}
static Hr dw_create_fallback(DwRules *b, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    DwRules *f = create(NULL, dw_fallback_methods, sizeof *f);
    if (!f) return NO_MEMORY;
    if (dw_rules_append(f, b)) {
        dw_rules_release(f);
        return NO_MEMORY;
    }
    *out = f;
    return 0;
}
static Hr dw_builder_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return BAD_ARG;
    if (!same(iid, &unknown) && !same(iid, &dw_builder_id)) return NO_INTERFACE;
    return dw_return_object(o, out);
}
static const void *const dw_builder_methods[] = {
    dw_builder_query, retain, dw_rules_release, dw_add_mapping, dw_add_mappings, dw_create_fallback
};
static Hr dw_fallback_builder(Object *factory, void **out) {
    (void)factory;
    if (!out) return POINTER;
    *out = create(NULL, dw_builder_methods, sizeof(DwRules));
    return *out ? 0 : NO_MEMORY;
}
// The font of a family that has the character, or NULL. The collection may be
// an application object, so use its interface only.
static Object *dw_covering_font(Object *collection, const uint16_t *family, unsigned weight,
                                unsigned style, unsigned stretch, uint32_t cp) {
    Object *entry = NULL, *font = NULL;
    unsigned index = 0;
    int found = 0;
    if (((Hr (*)(Object *, const uint16_t *, unsigned *, int *))collection->methods[5])
            (collection, family, &index, &found) || !found ||
        ((Hr (*)(Object *, unsigned, Object **))collection->methods[4])(collection, index, &entry) || !entry)
        return NULL;
    found = 0;
    if (((Hr (*)(Object *, unsigned, unsigned, unsigned, Object **))entry->methods[7])
            (entry, weight, stretch, style, &font)) font = NULL;
    dw_com_drop(entry);
    if (font && (((Hr (*)(Object *, uint32_t, int *))font->methods[12])(font, cp, &found) || !found)) {
        dw_com_drop(font);
        font = NULL;
    }
    return font;
}
static DwChoice dw_choose(const DwRules *f, uint32_t cp, const uint16_t *locale, Object *collection,
                          const uint16_t *family, unsigned weight, unsigned style, unsigned stretch) {
    DwChoice c = {NULL, 0, 0, NULL, 1.f};
    if (!collection) collection = &dw_fonts;
    if (family && *family) {
        c.font = dw_covering_font(collection, family, weight, style, stretch, cp);
        c.base = c.font != NULL;
    }
    for (unsigned i = 0; !c.font && i < f->count; i++) {
        const DwRule *r = f->rule[i];
        c.rule = r;
        if (r->system) {
            if (dw_glyph_index(cp)) dw_return_object(&dw_regular, (void **)&c.font);
            continue;
        }
        unsigned s = 0;
        while (s < r->spans && (cp < r->span[s].first || cp > r->span[s].last)) s++;
        if (s == r->spans || !dw_locale_covers(r->locale, locale) ||
            (r->base && (!family || !dw_same_text(r->base, family)))) continue;
        const uint16_t *name = r->name;
        for (c.name = 0; !c.font && c.name < r->names; name += dw_units(name) + 1) {
            c.font = dw_covering_font(r->collection ? r->collection : &dw_fonts, name,
                                      weight, style, stretch, cp);
            if (!c.font) c.name++;
        }
        if (c.font) c.scale = r->scale;
    }
    if (!c.font) c.rule = NULL, c.name = 0;
    return c;
}
// Return the first run of characters that resolve to the same font.
static Hr dw_map_chars(DwRules *f, Object *source, unsigned pos, unsigned len, Object *collection,
                       const uint16_t *family, unsigned weight, unsigned style, unsigned stretch,
                       unsigned *mapped, void **font, float *scale) {
    if (!mapped || !font || !scale) return POINTER;
    *mapped = 0;
    *font = NULL;
    *scale = 1.f;
    if (!source || weight < 1 || weight > 999 || style > 2 || stretch > 9) return BAD_ARG;
    if (!len) return 0;
    const uint16_t *text = NULL, *locale = NULL;
    unsigned count = 0, span = 0;
    typedef Hr (*GetText)(Object *, unsigned, const uint16_t **, unsigned *);
    typedef Hr (*GetLocale)(Object *, unsigned, unsigned *, const uint16_t **);
    Hr hr = ((GetText)source->methods[3])(source, pos, &text, &count);
    if (hr) return hr;
    if (!text || !count) return BAD_ARG;
    if (count > len) count = len;
    int localized = 0;
    for (unsigned i = 0; i < f->count; i++) localized |= f->rule[i]->locale && *f->rule[i]->locale;
    if (localized) {
        hr = ((GetLocale)source->methods[6])(source, pos, &span, &locale);
        if (hr) return hr;
        if (span && count > span) count = span;
    }
    DwChoice run = {NULL, 0, 0, NULL, 1.f};
    while (*mapped < count) {
        unsigned i = *mapped;
        uint32_t cp = text[i++];
        if (cp >= 0xd800 && cp <= 0xdbff && i < count && text[i] >= 0xdc00 && text[i] <= 0xdfff)
            cp = 0x10000 + ((cp - 0xd800) << 10) + text[i++] - 0xdc00;
        DwChoice next = dw_choose(f, cp, locale, collection, family, weight, style, stretch);
        if (!*mapped) run = next;
        else {
            dw_com_drop(next.font);
            if (next.rule != run.rule || next.name != run.name || next.base != run.base) break;
        }
        *mapped = i;
    }
    *font = run.font;
    *scale = run.scale;
    return 0;
}
static const void *const dw_fallback_methods[] = {dw_font_query, retain, dw_rules_release, dw_map_chars};
