// SPDX-License-Identifier: MIT
// Automation arrays. Storage starts inline. Growth may move the
// data to a separate buffer while keeping the public descriptor stable.
#pragma once

enum {
    SA_INDEX = 0x8002000bu, SA_LOCKED = 0x8002000du, SA_MAX_DEPTH = 32,
    SA_TYPED = 0x80, SA_BSTR = 0x100, SA_UNKNOWN = 0x200,
    SA_DISPATCH = 0x400, SA_VARIANT = 0x800, SA_RECORD = 0x20
};
_Static_assert(offsetof(SafeArray, bounds) == (sizeof(void *) == 8 ? 24 : 16) && sizeof(SafeBound) == 8,
               "SAFEARRAY layout");

// The DWORD immediately before a FADF_HAVEVARTYPE descriptor holds its
// element VARTYPE. Before a FADF_RECORD descriptor it is the IRecordInfo.
// Keep the allocation extent separate from public bounds.
typedef struct {
    u32 interface[4];
    void *data;
    u32 capacity, count, bytes, dims, type;
#if __SIZEOF_POINTER__ == 8
    u32 reserved[3]; // keeps the prefix next to the aligned descriptor
    union { RecordInfo *record; struct { u32 unused, tag; }; };
#else
    u32 reserved;
    union { RecordInfo *record; u32 tag; };
#endif
} SafeOwner;
_Static_assert(offsetof(SafeOwner, tag) + 4 == sizeof(SafeOwner) && sizeof(SafeOwner) % 16 == 0, "FADF_HAVEVARTYPE prefix");

static u32 sa_width(u16 type) {
    switch (type) {
    case VT_I1: case VT_UI1: return 1;
    case VT_I2: case VT_UI2: case VT_BOOL: return 2;
    case VT_I4: case VT_UI4: case VT_INT: case VT_UINT:
    case 4: case 10: return 4; // R4, ERROR
    case VT_DISPATCH: case VT_UNKNOWN: case VT_BSTR: return sizeof(void *);
    case 5: case 6: case 7: case 20: case 21: return 8; // R8, CY, DATE, I8, UI8
    case VT_VARIANT: return sizeof(Variant);
    case 14: return 16; // DECIMAL
    default: return 0;
    }
}

static u16 sa_flags(u16 type) {
    switch (type) {
    case VT_BSTR: return SA_TYPED | SA_BSTR;
    case VT_VARIANT: return SA_TYPED | SA_VARIANT;
    case VT_UNKNOWN: return SA_TYPED | SA_UNKNOWN;
    case VT_DISPATCH: return SA_TYPED | SA_DISPATCH;
    case VT_RECORD: return SA_RECORD;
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

// From SafeArrayAllocDescriptor, not from the memory of the caller.
static int sa_plain(const SafeArray *a) {
    return !(a->flags & (SA_TYPED | SA_RECORD | 7)); // FADF_AUTO, STATIC, EMBEDDED
}
static int sa_kind_fits(const SafeArray *a, u32 type) {
    if (!sa_plain(a)) return a->flags == sa_flags(type) && (type == VT_RECORD || a->width == sa_width(type));
    return (a->flags & 0xf00) == (sa_flags(type) & 0xf00) && (type == VT_UI1 || a->width == sa_width(type));
}
static SafeOwner *sa_check(const SafeArray *a) {
    if (!a || !(sa_plain(a) || a->flags & (SA_TYPED | SA_RECORD)) || !a->dims || !a->width || !a->data)
        return NULL;
    SafeOwner *h = (SafeOwner *)a - 1;
    u32 count;
    if (a->data != h->data || h->bytes > h->capacity ||
        h->dims != a->dims || h->type > UINT16_MAX ||
        !sa_kind_fits(a, h->type) || (h->type == VT_RECORD && !h->record) ||
        !sa_extent(a->bounds, a->dims, &count) || h->count != count ||
        (uint64_t)count * a->width != h->bytes)
        return NULL;
    return h;
}

static SafeArray *sa_allocate(u16 type, u32 dims, const SafeBound *bounds, int reverse, RecordInfo *record) {
    u32 count, width = sa_width(type);
    if (type == VT_RECORD && (!record || record->vt->size(record, &width))) return NULL;
    if (!width || !dims || dims > UINT16_MAX || !bounds || !sa_extent(bounds, dims, &count))
        return NULL;
    size_t header = sizeof(SafeOwner) + sizeof(SafeArray) + dims * sizeof(SafeBound);
    if (count > (INT32_MAX - header) / width) return NULL;
    SafeOwner *h = malloc(header + count * width);
    if (!h) return NULL;
    SafeArray *a = (SafeArray *)(h + 1);
    a->dims = dims;
    a->flags = sa_flags(type);
    a->width = width;
    a->locks = 0;
    a->data = a->bounds + dims;
    *h = (SafeOwner){.data = a->data, .capacity = count * width, .count = count,
                     .bytes = count * width, .dims = dims, .type = type};
    if (type == VT_RECORD) record->vt->add(h->record = record);
    else h->tag = type;
    for (u32 i = 0; i < dims; ++i)
        a->bounds[i] = bounds[reverse ? dims - 1 - i : i];
    for (u32 i = 0; i < h->bytes; ++i)
        ((uint8_t *)a->data)[i] = 0;
    return a;
}

SafeArray *__stdcall SafeArrayCreate(u16 type, u32 dims, const SafeBound *bounds) {
    // The descriptor stores dimensions in reverse creation order.
    return sa_allocate(type, dims, bounds, 1, NULL);
}
// The extra value is the IRecordInfo of records or the IID of interfaces.
SafeArray *__stdcall SafeArrayCreateEx(u16 type, u32 dims, const SafeBound *bounds, void *extra) {
    SafeArray *a = sa_allocate(type, dims, bounds, 1, extra);
    if (a && extra && (a->flags & (SA_UNKNOWN | SA_DISPATCH)))
        __builtin_memcpy(((SafeOwner *)a - 1)->interface, extra, 16);
    return a;
}
SafeArray *__stdcall SafeArrayCreateVectorEx(u16 type, int32_t lower, u32 count, void *extra) {
    SafeBound bound = {count, lower};
    return SafeArrayCreateEx(type, 1, &bound, extra);
}
u32 __stdcall SafeArrayGetRecordInfo(const SafeArray *a, void **out) {
    if (!a || !out) return AUTO_INVALID;
    *out = NULL;
    if (!(a->flags & SA_RECORD)) return AUTO_INVALID;
    RecordInfo *record = ((RecordInfo *const *)a)[-1];
    if (record) record->vt->add(record);
    *out = record;
    return 0;
}
u32 __stdcall SafeArraySetRecordInfo(SafeArray *a, void *info) {
    if (!a || !(a->flags & SA_RECORD)) return AUTO_INVALID;
    SafeOwner *h = (SafeOwner *)a - 1;
    RecordInfo *next = info, *old = h->record;
    u32 width = 0;
    if (next && next->vt->size(next, &width)) return AUTO_INVALID;
    // Existing elements keep the size they were allocated with.
    if (a->data && width != a->width) return AUTO_INVALID;
    if (next) next->vt->add(next);
    h->record = next;
    a->width = width;
    if (old) old->vt->release(old);
    return 0;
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
static u32 sa_check_range(SafeArray *a, unsigned depth, int destroy, u32 first) {
    SafeOwner *h = sa_check(a);
    if (!h || depth >= SA_MAX_DEPTH) return AUTO_INVALID;
    if (destroy && a->locks) return SA_LOCKED;
    if (h->type == VT_VARIANT) {
        const Variant *items = a->data;
        for (u32 i = first; i < h->count; ++i) {
            u16 type = items[i].type;
            if (!auto_valid_type(type)) return AUTO_BAD_TAG;
            if ((type & (VT_ARRAY | VT_BYREF)) == VT_ARRAY && items[i].object) {
                u32 hr = sa_check_range(items[i].object, depth + 1, destroy, 0);
                if (hr) return hr;
            }
        }
    }
    return 0;
}

static u32 sa_check_tree(SafeArray *a, unsigned depth, int destroy) {
    return sa_check_range(a, depth, destroy, 0);
}

static void sa_ref(void *obj, unsigned slot) {
    if (obj) {
        typedef u32 (__stdcall *Method)(void *);
        const Method *vt = *(const Method **)obj;
        vt[slot](obj);
    }
}

static u32 sa_clear_range(SafeOwner *h, u32 first, u32 end) {
    if (h->type == VT_RECORD) {
        u32 width = ((SafeArray *)(h + 1))->width;
        for (u32 i = first; i < end; ++i) h->record->vt->clear(h->record, (uint8_t *)h->data + (size_t)i * width);
        return 0;
    }
    if (h->type == VT_VARIANT) {
        Variant *items = h->data;
        for (u32 i = first; i < end; ++i) {
            u32 hr = VariantClear(items + i);
            if (hr) return hr;
        }
    } else if (h->type == VT_BSTR || h->type == VT_UNKNOWN || h->type == VT_DISPATCH) {
        void **items = h->data;
        for (u32 i = first; i < end; ++i) {
            void *value = items[i];
            items[i] = NULL;
            if (h->type == VT_BSTR) SysFreeString(value);
            else sa_ref(value, 2);
        }
    }
    return 0;
}

static void sa_forget_record(SafeOwner *h) {
    if (h->type == VT_RECORD && h->record) h->record->vt->release(h->record);
}
u32 __stdcall SafeArrayDestroy(SafeArray *a) {
    if (!a) return 0;
    if (!a->data && !a->locks && (sa_plain(a) || a->flags & (SA_TYPED | SA_RECORD))) { // after SafeArrayDestroyData
        SafeOwner *empty = (SafeOwner *)a - 1;
        sa_forget_record(empty);
        if (empty->data != a->bounds + a->dims) free(empty->data);
        free(empty);
        return 0;
    }
    u32 hr = sa_check_tree(a, 0, 1);
    if (hr) return hr;
    SafeOwner *h = (SafeOwner *)a - 1;
    ++a->locks;
    hr = sa_clear_range(h, 0, h->count);
    if (hr) {
        --a->locks;
        return hr;
    }
    if (h->data != a->bounds + a->dims) free(h->data);
    sa_forget_record(h);
    free(h);
    return 0;
}

u32 __stdcall SafeArrayRedim(SafeArray *a, const SafeBound *bound) {
    SafeOwner *h = sa_check(a);
    if (!h || !bound) return AUTO_INVALID;
    if (a->locks) return SA_LOCKED;
    // The rightmost dimension is stored first and has the largest stride.
    // Rebasing changes indices, not the order of the surviving cells.
    SafeBound next = *bound;
    u32 count, stride;
    if (!sa_extent(&next, 1, &count)) return AUTO_INVALID;
    if (!sa_extent(a->bounds + 1, a->dims - 1, &stride) ||
        (count && stride > INT32_MAX / a->width / count)) return AUTO_OOM;
    count *= stride;
    u32 bytes = count * a->width;
    if (count < h->count) {
        // A locked nested array in the retained prefix is unaffected.
        u32 hr = sa_check_range(a, 0, 1, count);
        if (hr) return hr;
        // Hide discarded cells before calling potentially reentrant Release.
        u32 old_count = h->count;
        SafeBound old = a->bounds[0];
        ++a->locks;
        a->bounds[0] = next;
        h->count = count;
        h->bytes = bytes;
        hr = sa_clear_range(h, count, old_count);
        if (hr) {
            a->bounds[0] = old;
            h->count = old_count;
            h->bytes = old_count * a->width;
        }
        --a->locks;
        return hr;
    }
    if (bytes > h->capacity) {
        void *storage = malloc(bytes);
        if (!storage) return AUTO_OOM;
        // Move ownership. Do not copy BSTRs or AddRef surviving objects.
        __builtin_memcpy(storage, h->data, h->bytes);
        if (h->data != a->bounds + a->dims) free(h->data);
        a->data = h->data = storage;
        h->capacity = bytes;
    }
    if (bytes > h->bytes)
        __builtin_memset((uint8_t *)h->data + h->bytes, 0, bytes - h->bytes);
    h->count = count;
    h->bytes = bytes;
    a->bounds[0] = next;
    return 0;
}

static u32 sa_copy_value(const SafeOwner *h, void *dest, const void *src) {
    u16 type = (u16)h->type;
    if (type == VT_RECORD) return h->record->vt->copy(h->record, src, dest);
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
        for (u32 i = 0; i < ((const SafeArray *)(h + 1))->width; ++i)
            ((uint8_t *)dest)[i] = ((const uint8_t *)src)[i];
    }
    return 0;
}

static int sa_offset(const SafeArray *a, const int32_t *indices, u32 *out) {
    u32 offset = 0;
    for (u32 i = 0; i < a->dims; ++i) {
        SafeBound b = a->bounds[i];
        u32 index = (u32)indices[a->dims - i - 1] - (u32)b.lower;
        if (index >= b.count) return 0;
        offset = offset * b.count + index;
    }
    *out = offset;
    return 1;
}

static u32 sa_element(SafeArray *a, const int32_t *indices, void *value, int put) {
    SafeOwner *h = sa_check(a);
    if (!h || !indices) return AUTO_INVALID;
    // Put takes BSTR and interface values directly. Get always takes an
    // output pointer, and the output storage need not be initialized.
    int direct = put && (h->type == VT_BSTR || h->type == VT_UNKNOWN || h->type == VT_DISPATCH);
    if (!direct && !value) return AUTO_INVALID;
    u32 offset;
    if (!sa_offset(a, indices, &offset)) return SA_INDEX;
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
        hr = sa_copy_value(h, cell, direct ? &value : value);
    } else if (h->type == VT_RECORD) {
        hr = sa_copy_value(h, value, cell);
    } else {
        union { Variant v; void *obj; u16 *s; } result = {0};
        hr = sa_copy_value(h, &result, cell);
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
    SafeArray *a = sa_allocate(h->type, src->dims, src->bounds, 0, h->type == VT_RECORD ? h->record : NULL);
    if (!a) return AUTO_OOM;
    __builtin_memcpy(((SafeOwner *)a - 1)->interface, h->interface, 16);
    ++src->locks;
    for (u32 i = 0; i < h->bytes; i += src->width) {
        hr = sa_copy_value(h, (uint8_t *)a->data + i, (uint8_t *)src->data + i);
        if (hr) break;
    }
    --src->locks;
    if (hr) SafeArrayDestroy(a);
    else *out = a;
    return hr;
}

u32 __stdcall SafeArrayGetElemsize(const SafeArray *a) { return a ? a->width : 0; }
u32 __stdcall SafeArrayGetVartype(const SafeArray *a, u16 *type) {
    if (!a || !type) return AUTO_INVALID;
    if (a->flags & SA_RECORD) *type = VT_RECORD;
    else if (a->flags & SA_TYPED) *type = (u16)((const u32 *)a)[-1];
    else if (a->flags & SA_BSTR) *type = VT_BSTR;
    else if (a->flags & SA_VARIANT) *type = VT_VARIANT;
    else if (a->flags & SA_DISPATCH) *type = VT_DISPATCH;
    else if (a->flags & SA_UNKNOWN) *type = VT_UNKNOWN;
    else return AUTO_INVALID;
    return 0;
}
// Locking also applies to descriptors which the caller built itself.
u32 __stdcall SafeArrayLock(SafeArray *a) {
    if (!a) return AUTO_INVALID;
    if (a->locks >= UINT16_MAX) return 0x8000ffffu;
    ++a->locks;
    return 0;
}
u32 __stdcall SafeArrayUnlock(SafeArray *a) {
    if (!a) return AUTO_INVALID;
    if (!a->locks) return 0x8000ffffu;
    --a->locks;
    return 0;
}
u32 __stdcall SafeArrayAccessData(SafeArray *a, void **out) {
    if (!a || !out) return AUTO_INVALID;
    u32 hr = SafeArrayLock(a);
    *out = hr ? NULL : a->data;
    return hr;
}
u32 __stdcall SafeArrayUnaccessData(SafeArray *a) { return SafeArrayUnlock(a); }
u32 __stdcall SafeArrayPtrOfIndex(SafeArray *a, const int32_t *indices, void **out) {
    u32 offset;
    if (!a || !indices || !out) return AUTO_INVALID;
    if (!sa_offset(a, indices, &offset)) return SA_INDEX;
    *out = (uint8_t *)a->data + (size_t)offset * a->width;
    return 0;
}
SafeArray *__stdcall SafeArrayCreateVector(u16 type, int32_t lower, u32 count) {
    SafeBound bound = {count, lower};
    return sa_allocate(type, 1, &bound, 0, NULL);
}
// A descriptor whose bounds and data follow later. The interface identifier
// belongs to arrays of interfaces and is kept in front of the descriptor.
u32 __stdcall SafeArrayAllocDescriptorEx(u16 type, u32 dims, SafeArray **out) {
    if (!out) return 0x80004003u;
    *out = NULL;
    if (!dims || dims > UINT16_MAX || (!sa_width(type) && type != VT_RECORD)) return AUTO_INVALID;
    size_t bytes = sizeof(SafeOwner) + sizeof(SafeArray) + dims * sizeof(SafeBound);
    SafeOwner *h = malloc(bytes);
    if (!h) return AUTO_OOM;
    __builtin_memset(h, 0, bytes);
    SafeArray *a = (SafeArray *)(h + 1);
    h->dims = a->dims = (u16)dims;
    h->type = type;
    if (type != VT_RECORD) h->tag = type; // records follow with SafeArraySetRecordInfo
    a->flags = sa_flags(type);
    a->width = sa_width(type);
    *out = a;
    return 0;
}
// Without a type: the caller fills in width, bounds and FADF_ flags.
u32 __stdcall SafeArrayAllocDescriptor(u32 dims, SafeArray **out) {
    u32 hr = SafeArrayAllocDescriptorEx(VT_UI1, dims, out);
    if (hr) return hr;
    (*out)->flags = 0;
    (*out)->width = 0;
    ((SafeOwner *)*out - 1)->type = 0;
    ((SafeOwner *)*out - 1)->tag = 0;
    return 0;
}
// What a descriptor without a type holds, from its flags and width.
static u32 sa_plain_type(const SafeArray *a) {
    return a->flags & SA_BSTR ? VT_BSTR : a->flags & SA_VARIANT ? VT_VARIANT : a->flags & SA_DISPATCH ? VT_DISPATCH
         : a->flags & SA_UNKNOWN ? VT_UNKNOWN : VT_UI1;
}
static int sa_interfaces(const SafeArray *a) {
    return a && (a->flags & SA_TYPED) && (a->flags & (SA_UNKNOWN | SA_DISPATCH));
}
u32 __stdcall SafeArraySetIID(SafeArray *a, const void *iid) {
    if (!sa_interfaces(a) || !iid) return AUTO_INVALID;
    __builtin_memcpy(((SafeOwner *)a - 1)->interface, iid, 16);
    return 0;
}
u32 __stdcall SafeArrayGetIID(const SafeArray *a, void *iid) {
    static const u32 none[4];
    if (!sa_interfaces(a) || !iid) return AUTO_INVALID;
    const u32 *known = ((const SafeOwner *)a - 1)->interface;
    // IUnknown or IDispatch, unless the owner named another one
    u32 standard[4] = {a->flags & SA_DISPATCH ? 0x20400 : 0, 0, 0xc0, 0x46000000};
    __builtin_memcpy(iid, __builtin_memcmp(known, none, 16) ? known : standard, 16);
    return 0;
}
u32 __stdcall SafeArrayCopyData(SafeArray *from, SafeArray *to) {
    SafeOwner *a = sa_check(from), *b = sa_check(to);
    if (!a || !b || a->type != b->type || from->width != to->width || a->dims != b->dims || a->count != b->count) return AUTO_INVALID;
    for (u32 i = 0; i < from->dims; ++i)
        if (from->bounds[i].count != to->bounds[i].count) return AUTO_INVALID;
    if (from == to) return 0;
    if (to->locks == UINT32_MAX || from->locks == UINT32_MAX) return AUTO_OVERFLOW;
    ++from->locks;
    ++to->locks;
    u32 hr = 0;
    for (u32 i = 0; i < a->bytes && !hr; i += from->width)
        hr = sa_copy_value(b, (uint8_t *)to->data + i, (const uint8_t *)from->data + i);
    --to->locks;
    --from->locks;
    return hr;
}
// Only a descriptor without data can go alone.
u32 __stdcall SafeArrayDestroyDescriptor(SafeArray *a) {
    if (!a) return 0;
    if (a->locks) return SA_LOCKED;
    return a->data ? AUTO_INVALID : SafeArrayDestroy(a);
}
// Release the elements and keep the descriptor for SafeArrayAllocData.
u32 __stdcall SafeArrayDestroyData(SafeArray *a) {
    if (!a) return AUTO_INVALID;
    u32 hr = sa_check_tree(a, 0, 1);
    if (hr) return hr;
    SafeOwner *h = (SafeOwner *)a - 1;
    ++a->locks;
    hr = sa_clear_range(h, 0, h->count);
    --a->locks;
    if (hr) return hr;
    if (h->data != a->bounds + a->dims) {
        free(h->data);
        h->data = NULL;
        h->capacity = 0;
    }
    a->data = NULL;
    return 0;
}
// The caller may have filled in the bounds of a new descriptor.
u32 __stdcall SafeArrayAllocData(SafeArray *a) {
    u32 count;
    if (!a || !(sa_plain(a) || a->flags & (SA_TYPED | SA_RECORD)) || a->data || !a->width || !sa_extent(a->bounds, a->dims, &count))
        return AUTO_INVALID;
    if (count > INT32_MAX / a->width) return AUTO_OOM;
    SafeOwner *h = (SafeOwner *)a - 1;
    if (sa_plain(a)) h->type = sa_plain_type(a);
    h->count = count;
    h->bytes = count * a->width;
    if (h->data && h->capacity < h->bytes) {
        if (h->data != a->bounds + a->dims) free(h->data);
        h->data = NULL;
    }
    if (!h->data) {
        if (!(h->data = malloc(h->bytes ? h->bytes : 1))) return AUTO_OOM;
        h->capacity = h->bytes;
    }
    __builtin_memset(h->data, 0, h->bytes);
    a->data = h->data;
    return 0;
}
