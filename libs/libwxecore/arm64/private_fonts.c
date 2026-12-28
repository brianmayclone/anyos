// SPDX-License-Identifier: MIT
// Private SFNT family metadata. Families own their metrics, so neither the
// source bytes nor the collection must survive a successful lookup.
#include "gdiplus_font.h"

typedef struct Entry {
    FontFamily family;
    struct Entry *next;
} Entry;
typedef struct { Entry *first, *last; int count; } Collection;
typedef struct Stream Stream;
u32 SHCreateStreamOnFileEx(const u16 *, u32, u32, int, Stream *, Stream **);
int wxe_finish_image_file(Stream *, int);
int wxe_read_image(void *, u8 **, u32 *);
int GdipCloneFontFamily(const FontFamily *, FontFamily **);

int GdipNewPrivateFontCollection(Collection **out) {
    if (!out) return INVALID;
    *out = NULL;
    if (!gdip_active()) return UNINITIALIZED;
    *out = malloc(sizeof **out);
    if (!*out) return NO_MEMORY;
    **out = (Collection){0};
    return OK;
}
int GdipDeletePrivateFontCollection(Collection **slot) {
    if (!slot || !*slot) return INVALID;
    Entry *e = (*slot)->first;
    while (e) {
        Entry *next = e->next;
        wxe_face_drop(e->family.face);
        free(e);
        e = next;
    }
    free(*slot);
    *slot = NULL;
    return OK;
}
int GdipGetFontCollectionFamilyCount(const Collection *c, int *out) {
    if (!c || !out) return INVALID;
    *out = c->count;
    return OK;
}
int GdipGetFontCollectionFamilyList(const Collection *c, int size, FontFamily **list, int *found) {
    if (!c || !found || !list || size < 0) return INVALID;
    int n = 0;
    *found = 0;
    for (Entry *e = c->first; e && n < size; e = e->next) {
        int status = GdipCloneFontFamily(&e->family, list+n);
        if (status) {
            while (n) { --n; wxe_face_drop(list[n]->face); free(list[n]); }
            return status;
        }
        ++n;
    }
    *found = n;
    return OK;
}
static u16 fold(u16 v) { return v >= 'A' && v <= 'Z' ? v + 32 : v; }
static Entry *find_family(const Collection *c, const u16 *name) {
    for (Entry *e = c->first; e; e = e->next) {
        int i = 0;
        while (name[i] && fold(name[i]) == fold(e->family.name[i])) ++i;
        if (!name[i] && !e->family.name[i]) return e;
    }
    return NULL;
}
int gp_private_family(const void *collection, const u16 *name, FontFamily **out) {
    Entry *e = find_family(collection, name);
    return e ? GdipCloneFontFamily(&e->family, out) : NO_FAMILY;
}

static unsigned be16(const u8 *p) { return p[0]*256u + p[1]; }
static u32 be32(const u8 *p) { return (be16(p)<<16) | be16(p+2); }
static int family_name(const u8 *names, u32 length, u16 *out) {
    if (length < 6 || be16(names) > 1) return 0;
    u32 count = be16(names+2), base = be16(names+4);
    if (6 + 12*count > base || base > length) return 0;
    int best = 0;
    for (u32 i = 0; i < count; ++i) {
        const u8 *r = names + 6 + 12*i;
        u32 platform = be16(r), id = be16(r+6), bytes = be16(r+8), at = base + be16(r+10);
        if ((platform != 0 && platform != 3) || id != 1 || !bytes || bytes > 62 || (bytes & 1) ||
            at > length || bytes > length-at) continue;
        int rank = be16(r+4) == 0x409 ? 2 : 1;
        if (rank <= best) continue;
        u16 candidate[32] = {0};
        unsigned j = 0;
        for (; j < bytes; j += 2)
            if (!(candidate[j/2] = be16(names+at+j))) break;
        if (j != bytes) continue;
        __builtin_memcpy(out, candidate, sizeof candidate);
        best = rank;
    }
    return best;
}
int GdipPrivateAddMemoryFont(Collection *c, const void *data, int length) {
    if (!c || !data || length <= 0) return INVALID;
    const u8 *p = data, *head = NULL, *hhea = NULL, *names = NULL;
    u32 size = length, name_size = 0;
    if (size < 12 || (be32(p) != 0x10000 && be32(p) != 0x4f54544f)) return NOT_TRUETYPE;
    unsigned count = be16(p+4);
    if (count > (size-12)/16) return NOT_TRUETYPE;
    for (unsigned i = 0; i < count; ++i) {
        const u8 *r = p+12+16*i;
        u32 offset = be32(r+8), n = be32(r+12);
        if (offset > size || n > size-offset) return NOT_TRUETYPE;
        switch (be32(r)) {
        case 0x68656164: if (n >= 54) head = p+offset; break; // head
        case 0x68686561: if (n >= 36) hhea = p+offset; break; // hhea
        case 0x6e616d65: names = p+offset; name_size = n; break; // name
        }
    }
    FontFamily f = {0};
    if (!head || !hhea || !names || be32(head+12) != 0x5f0f3cf5 ||
        !family_name(names, name_size, f.name)) return NOT_TRUETYPE;
    f.em = be16(head+18);
    f.ascent = (short)be16(hhea+4);
    f.descent = -(short)be16(hhea+6);
    f.spacing = f.ascent + f.descent + (short)be16(hhea+8);
    if (f.em < 16 || f.em > 16384 || f.ascent < 0 || f.descent < 0 ||
        f.spacing <= 0 || f.spacing > 65535) return NOT_TRUETYPE;
    if (find_family(c, f.name)) return OK;
    Entry *e = malloc(sizeof *e);
    if (!e) return NO_MEMORY;
    f.face = wxe_face_new(data, size);
    if (!f.face) { free(e); return NOT_TRUETYPE; }
    *e = (Entry){f, NULL};
    if (c->last) c->last->next = e;
    else c->first = e;
    c->last = e;
    ++c->count;
    return OK;
}
int GdipPrivateAddFontFile(Collection *c, const u16 *name) {
    if (!c || !name || !*name) return INVALID;
    Stream *s;
    u32 hr = SHCreateStreamOnFileEx(name, 0x20, 0x80, 0, NULL, &s);
    if (hr) return hr == 0x80070002 || hr == 0x80070003 ? 10 : FAILURE;
    u8 *data;
    u32 length;
    int status = wxe_read_image(s, &data, &length);
    wxe_finish_image_file(s, 0);
    if (status) return status;
    status = GdipPrivateAddMemoryFont(c, data, (int)length);
    free(data);
    return status;
}
