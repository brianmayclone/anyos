// SPDX-License-Identifier: MIT
// MSVC x64 RTTI. A vfptr points one slot past its complete object locator.
// The locator and all hierarchy references are relative to the owning PE.
#pragma once

typedef struct {
    U32 signature, offset, constructor, type, hierarchy, self;
} RttiLocator;
typedef struct {
    U32 signature, attributes, count, array;
} RttiHierarchy;
typedef struct {
    U32 type, enclosed;
    int32_t member, vbptr, vbtable;
    U32 attributes;
} RttiBase;

enum {
    RTTI_HIDDEN = 1, RTTI_AMBIGUOUS = 2, RTTI_PRIVATE = 4,
    RTTI_PRIVATE_PATH = 8, RTTI_VIRTUAL = 16, RTTI_LIMIT = 4096
};

static const void *rtti_span(const Image *img, U64 offset, U64 size) {
    return offset && !(offset & 3) ? span(img, offset, size) : NULL;
}

static const RttiLocator *rtti_locator(U64 object, Image *img) {
    if (!object)
        return NULL;
    U64 table;
    duplicate(&table, (const void *)object, sizeof table);
    if (!image_at(table, img))
        return NULL;
    U64 slot = table - (U64)img->base;
    if (slot < 8 || slot & 7)
        return NULL;
    U64 offset = *(const U64 *)(img->base + slot - 8) - (U64)img->base;
    const RttiLocator *loc = rtti_span(img, offset, sizeof *loc);
    if (!loc || loc->signature != 1 || loc->self != offset || loc->constructor ||
        loc->offset >= object || !rtti_span(img, loc->type, 18))
        return NULL;
    return loc;
}

__declspec(noreturn) void wxe_throw_bad_typeid(void);
EXPORT void *__RTtypeid(void *object) {
    Image image;
    const RttiLocator *loc = rtti_locator((U64)object, &image);
    // Only return a TypeDescriptor with a terminated decorated name.
    if (!loc || !same_type(&image, loc->type, &image, loc->type))
        wxe_throw_bad_typeid();
    return image.base + loc->type;
}

// A cast from a particular base first looks for its enclosing target.
// Otherwise it may cross to a unique public sibling of the most-derived
// object. Repeated source types are disambiguated by the actual subobject.
static void *rtti_cast(U64 input, int32_t vf_delta, U64 source, U64 target) {
    Image img, src, dst;
    const RttiLocator *loc = rtti_locator(input, &img);
    if (!loc || vf_delta < 0 || (U32)vf_delta > loc->offset ||
        !image_at(source, &src) || !image_at(target, &dst))
        return NULL;
    const RttiHierarchy *h = rtti_span(&img, loc->hierarchy, sizeof *h);
    if (!h || h->signature || !h->count || h->count > RTTI_LIMIT || (h->attributes & ~7u))
        return NULL;
    const U32 *array = rtti_span(&img, h->array, h->count * sizeof(U32));
    if (!array)
        return NULL;
    U64 start = input - loc->offset;
    U32 from = loc->offset - (U32)vf_delta;
    U32 src_rva = (U32)(source - (U64)src.base), dst_rva = (U32)(target - (U64)dst.base);
    U64 enclosing = 0, sibling = 0;
    U32 found = 0, end = 0, candidates = 0;
    for (U32 i = 0; i < h->count; ++i) {
        const RttiBase *b = rtti_span(&img, array[i], sizeof *b);
        if (!b || b->enclosed >= h->count - i || !rtti_span(&img, b->type, 18) ||
            (!i && (b->type != loc->type || b->enclosed + 1 != h->count || b->member)))
            return NULL;
        // A virtual displacement requires a vbtable. Never treat it as a
        // fixed offset, even if the primary subobject happens to be at 0.
        if (b->vbptr != -1 || b->member < 0 || (b->attributes & RTTI_VIRTUAL))
            return NULL;
        if (b->attributes & (RTTI_HIDDEN | RTTI_PRIVATE | RTTI_PRIVATE_PATH))
            continue;
        if (same_type(&img, b->type, &dst, dst_rva)) {
            end = i + b->enclosed;
            sibling = start + (U32)b->member;
            candidates += b->attributes & RTTI_AMBIGUOUS ? 2 : 1;
        }
        if ((U32)b->member == from && same_type(&img, b->type, &src, src_rva)) {
            if (found++)
                return NULL;
            if (i <= end)
                enclosing = sibling;
        }
    }
    return found ? (void *)(enclosing ? enclosing : candidates == 1 ? sibling : 0) : NULL;
}

__declspec(noreturn) void wxe_throw_bad_cast(void);
EXPORT void *__RTDynamicCast(void *input, int32_t vf_delta, const void *source,
                             const void *target, int reference) {
    void *result = rtti_cast((U64)input, vf_delta, (U64)source, (U64)target);
    if (!result && reference)
        wxe_throw_bad_cast();
    return result;
}
