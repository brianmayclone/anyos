// SPDX-License-Identifier: MIT
// PE32 Automation arrays. This subset owns the descriptor and storage as
// one allocation. No descriptor-only allocation or redimensioning API.
#pragma once

enum {
    SA_INDEX = 0x8002000bu, SA_LOCKED = 0x8002000du, SA_MAX_DEPTH = 32,
    SA_TYPED = 0x80, SA_BSTR = 0x100, SA_UNKNOWN = 0x200,
    SA_DISPATCH = 0x400, SA_VARIANT = 0x800
};
_Static_assert(offsetof(SafeArray, bounds) == 16 && sizeof(SafeBound) == 8,
               "PE32 SAFEARRAY layout");

// The DWORD immediately before a FADF_HAVEVARTYPE descriptor holds its
// element VARTYPE. Keep the allocation extent separate from public bounds.
typedef struct {
    u32 count, bytes, dims, type;
} SafeOwner;

static u32 sa_width(u16 type) {
    switch (type) {
    case VT_I1: case VT_UI1: return 1;
    case VT_I2: case VT_UI2: case VT_BOOL: return 2;
    case VT_I4: case VT_UI4: case VT_INT: case VT_UINT:
    case VT_DISPATCH: case VT_UNKNOWN: case VT_BSTR:
    case 4: case 10: return 4; // R4, ERROR
    case 5: case 6: case 7: case 20: case 21: return 8; // R8, CY, DATE, I8, UI8
    case VT_VARIANT: case 14: return 16; // DECIMAL
    default: return 0;
    }
}

static u16 sa_flags(u16 type) {
    switch (type) {
    case VT_BSTR: return SA_TYPED | SA_BSTR;
    case VT_VARIANT: return SA_TYPED | SA_VARIANT;
    case VT_UNKNOWN: return SA_TYPED | SA_UNKNOWN;
    case VT_DISPATCH: return SA_TYPED | SA_DISPATCH;
    default: return SA_TYPED;
    }
}

static int sa_extent(const SafeBound *bounds, u32 dims, u32 *count) {
    u32 total = 1;
    for (u32 i = 0; i < dims; ++i) {
        u32 n = bounds[i].count;
        int64_t last = (int64_t)bounds[i].lower + n - 1;
        if (last < INT32_MIN || last > INT32_MAX || (n && total > UINT32_MAX / n))
            return 0;
        total *= n;
    }
    *count = total;
    return 1;
}

static SafeOwner *sa_check(const SafeArray *a) {
    if (!a || !(a->flags & SA_TYPED) || !a->dims || !a->width ||
        a->data != a->bounds + a->dims)
        return NULL;
    SafeOwner *h = (SafeOwner *)a - 1;
    u32 count;
    if (h->dims != a->dims || h->type > UINT16_MAX ||
        a->flags != sa_flags(h->type) || a->width != sa_width(h->type) ||
        !sa_extent(a->bounds, a->dims, &count) || h->count != count ||
        (uint64_t)count * a->width != h->bytes)
        return NULL;
    return h;
}

static SafeArray *sa_allocate(u16 type, u32 dims, const SafeBound *bounds, int reverse) {
    u32 count, width = sa_width(type);
    if (!width || !dims || dims > UINT16_MAX || !bounds || !sa_extent(bounds, dims, &count))
        return NULL;
    size_t header = sizeof(SafeOwner) + sizeof(SafeArray) + dims * sizeof(SafeBound);
    if (count > (INT32_MAX - header) / width) return NULL;
    SafeOwner *h = malloc(header + count * width);
    if (!h) return NULL;
    *h = (SafeOwner){count, count * width, dims, type};
    SafeArray *a = (SafeArray *)(h + 1);
    a->dims = dims;
    a->flags = sa_flags(type);
    a->width = width;
    a->locks = 0;
    a->data = a->bounds + dims;
    for (u32 i = 0; i < dims; ++i)
        a->bounds[i] = bounds[reverse ? dims - 1 - i : i];
    for (u32 i = 0; i < h->bytes; ++i)
        ((uint8_t *)a->data)[i] = 0;
    return a;
}

SafeArray *__stdcall SafeArrayCreate(u16 type, u32 dims, const SafeBound *bounds) {
    // The descriptor stores dimensions in reverse creation order.
    return sa_allocate(type, dims, bounds, 1);
}
u32 __stdcall SafeArrayGetDim(const SafeArray *a) {
    return a ? a->dims : 0;
}
static u32 sa_bound(const SafeArray *a, u32 dimension, int32_t *out, int upper) {
    if (!a || !out) return AUTO_INVALID;
    if (!dimension || dimension > a->dims) return SA_INDEX;
    SafeBound b = a->bounds[a->dims - dimension];
    *out = upper ? (int32_t)((int64_t)b.lower + b.count - 1) : b.lower;
    return 0;
}
u32 __stdcall SafeArrayGetLBound(const SafeArray *a, u32 dim, int32_t *out) {
    return sa_bound(a, dim, out, 0);
}
u32 __stdcall SafeArrayGetUBound(const SafeArray *a, u32 dim, int32_t *out) {
    return sa_bound(a, dim, out, 1);
}

// Check nested arrays before mutation. Locked children leave owners intact.
static u32 sa_check_tree(SafeArray *a, unsigned depth, int destroy) {
    SafeOwner *h = sa_check(a);
    if (!h || depth >= SA_MAX_DEPTH) return AUTO_INVALID;
    if (destroy && a->locks) return SA_LOCKED;
    if (h->type == VT_VARIANT) {
        const Variant *items = a->data;
        for (u32 i = 0; i < h->count; ++i) {
            u16 type = items[i].type;
            if (!auto_valid_type(type)) return AUTO_BAD_TAG;
            if ((type & (VT_ARRAY | VT_BYREF)) == VT_ARRAY && items[i].object) {
                u32 hr = sa_check_tree(items[i].object, depth + 1, destroy);
                if (hr) return hr;
            }
        }
    }
    return 0;
}

static void sa_ref(void *obj, unsigned slot) {
    if (obj) {
        typedef u32 (__stdcall *Method)(void *);
        const Method *vt = *(const Method **)obj;
        vt[slot](obj);
    }
}

u32 __stdcall SafeArrayDestroy(SafeArray *a) {
    if (!a) return 0;
    u32 hr = sa_check_tree(a, 0, 1);
    if (hr) return hr;
    SafeOwner *h = (SafeOwner *)a - 1;
    ++a->locks;
    if (h->type == VT_VARIANT) {
        Variant *items = a->data;
        for (u32 i = 0; i < h->count; ++i) {
            hr = VariantClear(items + i);
            if (hr) {
                --a->locks;
                return hr;
            }
        }
    } else if (h->type == VT_BSTR || h->type == VT_UNKNOWN || h->type == VT_DISPATCH) {
        void **items = a->data;
        for (u32 i = 0; i < h->count; ++i) {
            void *value = items[i];
            items[i] = NULL;
            if (h->type == VT_BSTR) SysFreeString(value);
            else sa_ref(value, 2);
        }
    }
    free(h);
    return 0;
}

static u32 sa_copy_value(u16 type, void *dest, const void *src) {
    if (type == VT_VARIANT) return VariantCopy(dest, src);
    if (type == VT_BSTR) {
        u16 *s = *(u16 *const *)src;
        u16 *copy = s ? SysAllocStringByteLen((const char *)s, SysStringByteLen(s)) : NULL;
        if (s && !copy) return AUTO_OOM;
        SysFreeString(*(u16 **)dest);
        *(u16 **)dest = copy;
    } else if (type == VT_UNKNOWN || type == VT_DISPATCH) {
        void *obj = *(void *const *)src;
        sa_ref(obj, 1);
        void *old = *(void **)dest;
        *(void **)dest = obj;
        sa_ref(old, 2);
    } else {
        for (u32 i = 0; i < sa_width(type); ++i)
            ((uint8_t *)dest)[i] = ((const uint8_t *)src)[i];
    }
    return 0;
}

static u32 sa_element(SafeArray *a, const int32_t *indices, void *value, int put) {
    SafeOwner *h = sa_check(a);
    if (!h || !indices) return AUTO_INVALID;
    // Put takes BSTR and interface values directly. Get always takes an
    // output pointer, and the output storage need not be initialized.
    int direct = put && (h->type == VT_BSTR || h->type == VT_UNKNOWN || h->type == VT_DISPATCH);
    if (!direct && !value) return AUTO_INVALID;
    u32 offset = 0;
    for (u32 i = 0; i < a->dims; ++i) {
        SafeBound b = a->bounds[i];
        u32 index = (u32)indices[a->dims - i - 1] - (u32)b.lower;
        if (index >= b.count) return SA_INDEX;
        offset = offset * b.count + index;
    }
    // Include the receiving array in the nesting limit. A copy that is
    // valid as a root must not create a parent that can no longer be freed.
    if (put && h->type == VT_VARIANT) {
        const Variant *v = value;
        if ((v->type & (VT_ARRAY | VT_BYREF)) == VT_ARRAY && v->object) {
            u32 hr = sa_check_tree(v->object, 1, 0);
            if (hr) return hr;
        }
    }
    if (a->locks == UINT32_MAX) return AUTO_OVERFLOW;
    ++a->locks;
    uint8_t *cell = (uint8_t *)a->data + offset * a->width;
    u32 hr;
    if (put) {
        hr = sa_copy_value(h->type, cell, direct ? &value : value);
    } else {
        union { Variant v; void *obj; u16 *s; } result = {0};
        hr = sa_copy_value(h->type, &result, cell);
        if (!hr)
            for (u32 i = 0; i < a->width; ++i)
                ((uint8_t *)value)[i] = ((uint8_t *)&result)[i];
    }
    --a->locks;
    return hr;
}

u32 __stdcall SafeArrayGetElement(SafeArray *a, const int32_t *indices, void *out) {
    return sa_element(a, indices, out, 0);
}
u32 __stdcall SafeArrayPutElement(SafeArray *a, const int32_t *indices, void *value) {
    return sa_element(a, indices, value, 1);
}

u32 __stdcall SafeArrayCopy(SafeArray *src, SafeArray **out) {
    if (!out) return AUTO_INVALID;
    *out = NULL;
    if (!src) return 0;
    u32 hr = sa_check_tree(src, 0, 0);
    if (hr) return hr;
    SafeOwner *h = (SafeOwner *)src - 1;
    if (src->locks == UINT32_MAX) return AUTO_OVERFLOW;
    SafeArray *a = sa_allocate(h->type, src->dims, src->bounds, 0);
    if (!a) return AUTO_OOM;
    ++src->locks;
    for (u32 i = 0; i < h->bytes; i += src->width) {
        hr = sa_copy_value(h->type, (uint8_t *)a->data + i, (uint8_t *)src->data + i);
        if (hr) break;
    }
    --src->locks;
    if (hr) SafeArrayDestroy(a);
    else *out = a;
    return hr;
}
