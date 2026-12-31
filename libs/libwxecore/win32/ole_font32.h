// SPDX-License-Identifier: MIT
// OLEAUT32 standard fonts for PE32 clients. IFont and its Automation face
// share the descriptor. A property change retires the current HFONT, but an
// explicit AddRefHfont keeps that realization alive across later edits.
#pragma once

u32 __stdcall CreateFontW(int, int, int, int, int, u32, u32, u32, u32, u32, u32, u32, u32, const u16 *);
int __stdcall DeleteObject(u32);
u32 __stdcall CreateCompatibleDC(u32);
int __stdcall DeleteDC(u32);
u32 __stdcall SelectObject(u32, u32);
int __stdcall GetTextMetricsW(u32, void *);
int __stdcall GetDeviceCaps(u32, int);

typedef struct {
    u32 bytes;
    const u16 *name;
    int64_t size;
    int16_t weight, charset;
    int italic, underline, strike;
} FontDesc32;
_Static_assert(sizeof(FontDesc32) == 32 && offsetof(FontDesc32, italic) == 20, "FONTDESC");

typedef struct OleFont OleFont;
typedef struct { void *const *vt; OleFont *font; } FontFace;
typedef struct FontHandle {
    struct FontHandle *next;
    u32 value, pins;
} FontHandle;
struct OleFont {
    FontFace base, dispatch;
    u32 refs;
    FontDesc32 desc;
    int logical, himetric;
    FontHandle *current, *handles;
};

enum { FONT_POINTER = 0x80004003u, FONT_FAIL = 0x80004005u, FONT_MEMBER = 0x80020003u };
static const u32 font_iid[4] = {0xbef6e002, 0x101aa874, 0xaa00ba8b, 0xab0c3000};

static u32 __stdcall font_add(FontFace *face) {
    return __atomic_add_fetch(&face->font->refs, 1, __ATOMIC_RELAXED);
}
static void font_retire(OleFont *f, FontHandle *h) {
    if (!h || h->pins) return;
    FontHandle **at = &f->handles;
    while (*at && *at != h) at = &(*at)->next;
    if (*at) {
        *at = h->next;
        DeleteObject(h->value);
        free(h);
    }
}
static void font_changed(OleFont *f) {
    font_retire(f, f->current);
    f->current = NULL;
}
static u32 __stdcall font_release(FontFace *face) {
    OleFont *f = face->font;
    u32 refs = __atomic_sub_fetch(&f->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        while (f->handles) {
            FontHandle *h = f->handles;
            f->handles = h->next;
            if (!h->pins) DeleteObject(h->value);
            free(h);
        }
        SysFreeString((u16 *)f->desc.name);
        free(f);
    }
    return refs;
}
static u32 __stdcall font_query(FontFace *face, const u32 *id, FontFace **out) {
    if (!out) return FONT_POINTER;
    *out = NULL;
    if (!id) return FONT_POINTER;
    if (!id[1] && id[2] == 0xc0 && id[3] == 0x46000000) {
        if (!id[0]) *out = &face->font->base; // IUnknown
        if (id[0] == 0x20400) *out = &face->font->dispatch;
    } else if (id[1] == font_iid[1] && id[2] == font_iid[2] && id[3] == font_iid[3]) {
        if (id[0] == font_iid[0]) *out = &face->font->base;
        if (id[0] == 0xbef6e003) *out = &face->font->dispatch;
    }
    if (!*out) return 0x80004002u;
    font_add(face);
    return 0;
}

static u32 __stdcall font_name(FontFace *face, u16 **out) {
    if (!out) return FONT_POINTER;
    return (*out = SysAllocString(face->font->desc.name)) ? 0 : AUTO_OOM;
}
static u32 __stdcall font_set_name(FontFace *face, const u16 *name) {
    if (!name) return AUTO_INVALID;
    u16 *copy = SysAllocString(name);
    if (!copy) return AUTO_OOM;
    SysFreeString((u16 *)face->font->desc.name);
    face->font->desc.name = copy;
    font_changed(face->font);
    return 0;
}
#define FONT_PROPERTY(field, type, valid) \
    static u32 __stdcall font_##field(FontFace *face, type *out) { \
        if (!out) return FONT_POINTER; \
        *out = face->font->desc.field; \
        return 0; \
    } \
    static u32 __stdcall font_set_##field(FontFace *face, type n) { \
        if (!(valid)) return AUTO_INVALID; \
        if (n != face->font->desc.field) { \
            face->font->desc.field = n; \
            font_changed(face->font); \
        } \
        return 0; \
    }
FONT_PROPERTY(size, int64_t, n > 0)
FONT_PROPERTY(italic, int, 1)
FONT_PROPERTY(underline, int, 1)
FONT_PROPERTY(strike, int, 1)
FONT_PROPERTY(weight, int16_t, n >= 0 && n <= 1000)
FONT_PROPERTY(charset, int16_t, (u16)n <= 255)
#undef FONT_PROPERTY

static u32 __stdcall font_bold(FontFace *face, int *out) {
    if (!out) return FONT_POINTER;
    *out = face->font->desc.weight > 550;
    return 0;
}
static u32 __stdcall font_set_bold(FontFace *face, int n) {
    return font_set_weight(face, n ? 700 : 400);
}
static u32 __stdcall font_handle(FontFace *face, u32 *out) {
    if (!out) return FONT_POINTER;
    *out = 0;
    OleFont *f = face->font;
    if (!f->current) {
        const FontDesc32 *d = &f->desc;
        // CY units are one ten-thousandth of a point. One inch is 2540 HIMETRIC units.
        double height = (double)d->size * 2540.0 * f->logical / (720000.0 * f->himetric);
        if (height > INT32_MAX - 1) return AUTO_OVERFLOW;
        FontHandle *h = malloc(sizeof *h);
        if (!h) return AUTO_OOM;
        int pixels = (int)(height + 0.5);
        u32 value = CreateFontW(pixels ? -pixels : -1, 0, 0, 0, d->weight, !!d->italic, !!d->underline,
                                !!d->strike, d->charset, 0, 0, 0, 0, d->name);
        if (!value) { free(h); return FONT_FAIL; }
        *h = (FontHandle){f->handles, value, 0};
        f->current = f->handles = h;
    }
    *out = f->current->value;
    return 0;
}

u32 __stdcall OleCreateFontIndirect(const FontDesc32 *, const u32 *, FontFace **);
static u32 __stdcall font_clone(FontFace *face, FontFace **out) {
    u32 hr = OleCreateFontIndirect(&face->font->desc, font_iid, out);
    if (!hr) {
        (*out)->font->logical = face->font->logical;
        (*out)->font->himetric = face->font->himetric;
    }
    return hr;
}
static u32 __stdcall font_equal(FontFace *face, FontFace *other) {
    if (!other) return FONT_POINTER;
    // Use the interface even when the other object has a different implementation.
    const FontDesc32 *d = &face->font->desc;
    u16 *name = NULL;
    u32 hr = ((u32 (__stdcall *)(void *, u16 **))other->vt[3])(other, &name);
    if (hr) return hr;
    int same = name && CompareStringW(0x400, 1, d->name, -1, name, -1) == 2;
    SysFreeString(name);
    if (!same) return 1;
#define FONT_COMPARE(slot, type, field) do { \
    type value = 0; \
    hr = ((u32 (__stdcall *)(void *, type *))other->vt[slot])(other, &value); \
    if (hr || value != d->field) return hr ? hr : 1; \
} while (0)
    FONT_COMPARE(5, int64_t, size);
    FONT_COMPARE(9, int, italic);
    FONT_COMPARE(11, int, underline);
    FONT_COMPARE(13, int, strike);
    FONT_COMPARE(15, int16_t, weight);
    FONT_COMPARE(17, int16_t, charset);
#undef FONT_COMPARE
    return 0;
}
static u32 __stdcall font_ratio(FontFace *face, int logical, int himetric) {
    if (logical <= 0 || himetric <= 0) return AUTO_INVALID;
    OleFont *f = face->font;
    if (logical != f->logical || himetric != f->himetric) {
        f->logical = logical;
        f->himetric = himetric;
        font_changed(f);
    }
    return 0;
}
static u32 __stdcall font_metrics(FontFace *face, void *out) {
    if (!out) return FONT_POINTER;
    u32 h;
    u32 hr = font_handle(face, &h);
    if (hr) return hr;
    u32 dc = CreateCompatibleDC(0);
    if (!dc) return FONT_FAIL;
    u32 old = SelectObject(dc, h);
    int ok = old && GetTextMetricsW(dc, out);
    if (old) SelectObject(dc, old);
    DeleteDC(dc);
    return ok ? 0 : FONT_FAIL;
}
static u32 __stdcall font_pin(FontFace *face, u32 value) {
    for (FontHandle *h = face->font->handles; h; h = h->next) {
        if (h->value != value) continue;
        ++h->pins;
        return 0;
    }
    return AUTO_INVALID;
}
static u32 __stdcall font_unpin(FontFace *face, u32 value) {
    for (FontHandle *h = face->font->handles; h; h = h->next) {
        if (h->value != value || !h->pins) continue;
        if (!--h->pins && h != face->font->current) font_retire(face->font, h);
        return 0;
    }
    return AUTO_INVALID;
}
static u32 __stdcall font_hdc(FontFace *face, u32 dc) {
    int dpi = dc ? GetDeviceCaps(dc, 90) : 96;
    return dpi > 0 ? font_ratio(face, dpi, 2540) : AUTO_INVALID;
}

// IFontDisp has no extra vtable entries. The eight font properties are
// available by name or by the standard DISPIDs, without a type library.
static u32 __stdcall font_type_count(FontFace *face, u32 *out) {
    (void)face;
    if (!out) return FONT_POINTER;
    *out = 0;
    return 0;
}
static u32 __stdcall font_type_info(FontFace *face, u32 index, u32 lcid, void **out) {
    (void)face; (void)index; (void)lcid;
    if (!out) return FONT_POINTER;
    *out = NULL;
    return 0x8002000bu; // DISP_E_BADINDEX
}
static u32 __stdcall font_ids_of_names(FontFace *face, const void *iid, const u16 **names,
                                      u32 count, u32 lcid, u32 *out) {
    static const u16 *const fields[] = {L"Name", NULL, L"Size", L"Bold", L"Italic",
                                        L"Underline", L"Strikethrough", L"Weight", L"Charset"};
    (void)face; (void)iid;
    if (!names || !out || !count || !names[0]) return AUTO_INVALID;
    for (u32 j = 0; j < count; ++j) out[j] = UINT32_MAX;
    for (u32 i = 0; i < sizeof fields / sizeof fields[0]; ++i) {
        if (fields[i] && CompareStringW(lcid ? lcid : 0x400, 1, names[0], -1, fields[i], -1) == 2) {
            out[0] = i;
            break;
        }
    }
    return out[0] == UINT32_MAX || count != 1 ? 0x80020006u : 0;
}
static u32 __stdcall font_invoke(FontFace *face, u32 id, const void *iid, u32 lcid, u16 flags,
                                const AutoParams *args, Variant *out, void *exception, u32 *error) {
    enum { CURRENCY = 6, BAD_COUNT = 0x8002000eu };
    (void)iid; (void)lcid; (void)exception;
    if (id == 1 || id > 8) return FONT_MEMBER;
    const FontDesc32 *d = &face->font->desc;
    u16 type = !id ? VT_BSTR : id == 2 ? CURRENCY : id <= 6 ? VT_BOOL : VT_I2;
    if (flags & 2) { // DISPATCH_PROPERTYGET
        if (!out) return FONT_POINTER;
        if (args && args->count) return BAD_COUNT;
        *out = (Variant){.type = type};
        switch (id) {
        case 0: return font_name(face, &out->string);
        case 2: out->bits = d->size; break;
        case 3: out->boolean = d->weight > 550 ? -1 : 0; break;
        case 4: out->boolean = d->italic ? -1 : 0; break;
        case 5: out->boolean = d->underline ? -1 : 0; break;
        case 6: out->boolean = d->strike ? -1 : 0; break;
        case 7: out->number = d->weight; break;
        case 8: out->number = d->charset; break;
        }
        return 0;
    }
    if (!(flags & 4)) return FONT_MEMBER;
    if (!args || args->count != 1 || !args->args) return BAD_COUNT;
    if (args->named && (args->named != 1 || !args->ids || args->ids[0] != (u32)-3)) return 0x80020004u;
    Variant arg = {0};
    u32 hr = VariantCopyInd(&arg, args->args);
    if (!hr && arg.type != type) hr = VariantChangeType(&arg, &arg, 0, type);
    if (hr) {
        if (error) *error = 0;
    } else {
        switch (id) {
        case 0: hr = font_set_name(face, arg.string); break;
        case 2: hr = font_set_size(face, (int64_t)arg.bits); break;
        case 3: hr = font_set_bold(face, !!arg.boolean); break;
        case 4: hr = font_set_italic(face, !!arg.boolean); break;
        case 5: hr = font_set_underline(face, !!arg.boolean); break;
        case 6: hr = font_set_strike(face, !!arg.boolean); break;
        case 7: hr = font_set_weight(face, (int16_t)arg.number); break;
        case 8: hr = font_set_charset(face, (int16_t)arg.number); break;
        }
    }
    VariantClear(&arg);
    return hr;
}

u32 __stdcall OleCreateFontIndirect(const FontDesc32 *desc, const u32 *iid, FontFace **out) {
    static void *const base[] = {
        font_query, font_add, font_release, font_name, font_set_name, font_size, font_set_size,
        font_bold, font_set_bold, font_italic, font_set_italic, font_underline, font_set_underline,
        font_strike, font_set_strike, font_weight, font_set_weight, font_charset, font_set_charset,
        font_handle, font_clone, font_equal, font_ratio, font_metrics, font_pin, font_unpin, font_hdc
    };
    static void *const dispatch[] = {
        font_query, font_add, font_release, font_type_count, font_type_info, font_ids_of_names, font_invoke
    };
    static const FontDesc32 defaults = {sizeof(FontDesc32), L"MS Sans Serif", 80000, 400, 0, 0, 0, 0};
    if (!out) return FONT_POINTER;
    *out = NULL;
    if (!desc) desc = &defaults;
    if (!iid || desc->bytes < sizeof *desc || desc->size <= 0 ||
        desc->weight < 0 || desc->weight > 1000 || (u16)desc->charset > 255) return AUTO_INVALID;
    OleFont *f = malloc(sizeof *f);
    if (!f) return AUTO_OOM;
    *f = (OleFont){.base = {base, f}, .dispatch = {dispatch, f}, .refs = 1, .desc = *desc,
                   .logical = 96, .himetric = 2540};
    f->desc.name = SysAllocString(desc->name ? desc->name : defaults.name);
    if (!f->desc.name) { free(f); return AUTO_OOM; }
    u32 hr = font_query(&f->base, iid, out);
    font_release(&f->base);
    return hr;
}
