// SPDX-License-Identifier: MIT
// DLGTEMPLATE and DLGTEMPLATEEX use 16-bit fields on both PE architectures.
#pragma once
typedef struct {
    const u8 *p;
    u32 remaining;
    int bad;
} Reader;
typedef struct {
    const u16 *class_name, *title;
    u32 style, extended, id;
#ifdef _M_IX86
    u32 image_id;
#else
    const u16 *image; // resource name or identifier of a static image
#endif
    int x, y, w, h;
} Item;
typedef struct {
    Item frame, items[128];
    u32 count, font;
    u16 weight;
    u8 italic, charset;
    const u16 *face;
#ifndef _M_IX86
    const u16 *menu;
#endif
} Template;
static void skip(Reader *r, u32 n) {
    if (r->bad || n > r->remaining) {
        r->bad = 1;
        return;
    }
    r->p += n;
    r->remaining -= n;
}
static u16 word(Reader *r) {
    const u8 *p = r->p;
    skip(r, 2);
    return r->bad ? 0 : p[0] | (p[1] << 8);
}
static u32 dword(Reader *r) {
    u32 lo = word(r);
    return lo | ((u32)word(r) << 16);
}
static const u16 *field(Reader *r) {
    const u16 *start = (const u16 *)r->p;
    u16 first = word(r);
    if (first == 0xffff)
        return (const u16 *)(uintptr_t)word(r);
    if (first)
        while (word(r)) {
        }
    return start;
}
static void geometry(Reader *r, Item *i) {
    i->x = (int16_t)word(r);
    i->y = (int16_t)word(r);
    i->w = (int16_t)word(r);
    i->h = (int16_t)word(r);
    if (i->w < 0 || i->h < 0)
        r->bad = 1;
}
static int parse(Reader r, Template *t) {
    if (r.remaining < 18 || ((uintptr_t)(r.p) & 1))
        return 0;
    static const u16 *const classes[] = {L"Button",  L"Edit",      L"Static",
                                         L"ListBox", L"ScrollBar", L"ComboBox"};
    Item *f = &t->frame;
    u32 first = dword(&r);
    int ex = first == 0xffff0001;
    if (ex) {
        skip(&r, 4); // help ID
        f->extended = dword(&r);
        f->style = dword(&r);
    } else {
        f->style = first;
        f->extended = dword(&r);
    }
    t->count = word(&r);
    if (t->count > 128)
        return 0;
    geometry(&r, f);
    const u16 *menu = field(&r);
    f->class_name = field(&r);
    f->title = field(&r);
    // A named class is dispatched separately by the Win64 dialog manager.
    if (r.bad || (uintptr_t)(f->class_name) <= 65535 ||
        (uintptr_t)(f->title) <= 65535)
        return 0;
#ifdef _M_IX86
    if ((uintptr_t)menu <= 65535 || *menu) return 0;
#else
    t->menu = (uintptr_t)menu <= 65535 || *menu ? menu : NULL;
#endif
    t->font = 8;
    t->weight = 400;
    t->italic = 0;
    t->charset = 1;
    t->face = NULL;
    if (f->style & 0x40) {
        t->font = word(&r);
        if (t->font == 0x7fff) { // the font of message boxes, without further fields
            t->font = 8;
        } else {
            if (ex) {
                t->weight = word(&r);
                u16 attributes = word(&r);
                t->italic = (u8)attributes;
                t->charset = attributes >> 8;
            }
            t->face = field(&r);
            if (r.bad || (uintptr_t)t->face <= 65535) return 0;
        }
    }
    if (t->font < 1 || t->font > 96)
        return 0;
    for (u32 j = 0; j < t->count; j++) {
        Item *i = &t->items[j];
        skip(&r, (-(uintptr_t)(r.p)) & 3);
        if (ex) {
            skip(&r, 4);
            i->extended = dword(&r);
            i->style = dword(&r);
        } else {
            i->style = dword(&r);
            i->extended = dword(&r);
        }
        geometry(&r, i);
        i->id = ex ? dword(&r) : word(&r);
        i->class_name = field(&r);
        if ((uintptr_t)(i->class_name) <= 65535) {
            unsigned k = (unsigned)(uintptr_t)i->class_name - 0x80;
            if (k >= 6)
                return 0;
            i->class_name = classes[k];
        }
        i->title = field(&r);
#ifdef _M_IX86
        i->image_id = 0;
#else
        i->image = NULL;
#endif
        if ((uintptr_t)i->title <= 65535) {
#ifdef _M_X64
            // anyUI static controls render text. Use the native font's
            // symbol for stock dialog icons. Keep application resources
            // distinct and never treat an ordinal as a string pointer.
            static const u16 *const symbols[] = {L"\u2297", L"?", L"\u26a0", L"\u24be"};
            unsigned index = (unsigned)(uintptr_t)i->title - 0x7f01;
            if (r.bad || !i->title) return 0;
            if (i->class_name[0] == 0) return 0;
            for (unsigned k = 0; k < 6; ++k)
                if ((i->class_name[k] | 32) != (L"static"[k] | 32)) return 0;
            if (i->class_name[6]) return 0;
            if ((i->style & 31) == 3 && index < 4) {
                i->title = symbols[index];
            } else {
                if ((i->style & 31) != 3 && (i->style & 31) != 14) return 0;
                i->image = i->title;
                i->title = L"";
            }
#else
            if (r.bad || !i->title) return 0;
            for (unsigned k = 0; k < 6; ++k)
                if ((i->class_name[k] | 32) != (L"static"[k] | 32)) return 0;
            if (i->class_name[6]) return 0;
            // Keep ordinals away from the string marshaler. The control
            // receives the resource after it has a native child handle.
            if ((i->style & 31) != 3 && (i->style & 31) != 14) return 0;
            i->image_id = (u32)(uintptr_t)i->title;
            i->title = L"";
#endif
        }
        u32 extra = word(&r);
        if (extra) {
            if (!ex && extra < 2)
                return 0;
            skip(&r, ex ? extra : extra - 2);
        }
        if (r.bad)
            return 0;
    }
    return !r.bad;
}
