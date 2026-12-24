// SPDX-License-Identifier: MIT
// PropVariantClear, PropVariantCopy and FreePropVariantArray. What a PROPVARIANT
// has in common with a VARIANT is left to VariantClear and VariantCopy.
#include "dispatcher.h"
#include "propvariant.h"
#define API __stdcall
void *API CoTaskMemAlloc(size_t);
void API CoTaskMemFree(void *);

enum { INVALID = 0x80070057u, OOM = 0x8007000eu, UNKNOWN_TYPE = 0x80030057u }; // STG_E_INVALIDPARAMETER
u32 WIN(PropVariantClear, 4) PropVariantClear(PropVariant *);
u32 WIN(PropVariantCopy, 8) PropVariantCopy(PropVariant *, const PropVariant *);
typedef struct { u32 bytes, format; void *data; } ClipData; // The bytes count the format too.
typedef struct { uint8_t version[16]; void *stream; } VersionedStream;

static void hold(void *object) { if (object) (*(u32 (API ***)(void *))object)[1](object); }
static void release(void *object) { if (object) (*(u32 (API ***)(void *))object)[2](object); }

// Bytes of one element of a vector, 0 when there is no vector of the type.
static u32 width(u16 type) {
    switch (type) {
    case VT_I1: case VT_UI1: return 1;
    case VT_I2: case VT_UI2: case VT_BOOL: return 2;
    case VT_I4: case VT_UI4: case 4: case 10: return 4; // VT_R4, VT_ERROR
    case 5: case 6: case 7: case 20: case 21: case VT_FILETIME: return 8; // VT_R8, VT_CY, VT_DATE, VT_I8, VT_UI8
    case VT_CLSID: return 16;
    case VT_BSTR: case VT_LPSTR: case VT_LPWSTR: return sizeof(void *);
    case VT_CF: return sizeof(ClipData);
    case VT_VARIANT: return sizeof(PropVariant);
    default: return 0;
    }
}
// A copy of a block. NULL and an empty block stay NULL.
static u32 copy_block(void **out, const void *data, size_t bytes) {
    *out = NULL;
    if (!data || !bytes) return 0;
    if (!(*out = CoTaskMemAlloc(bytes))) return OOM;
    __builtin_memcpy(*out, data, bytes);
    return 0;
}
static u32 copy_text(void **out, const void *text, int wide) {
    size_t n = 0;
    if (text && wide) while (((const u16 *)text)[n++]) {}
    else if (text) while (((const char *)text)[n++]) {}
    return copy_block(out, text, n << wide);
}
static u32 copy_clip(ClipData *to, const ClipData *from) {
    *to = *from;
    return copy_block(&to->data, from->data, from->bytes > 4 ? from->bytes - 4 : 0);
}

static u32 clear_element(u16 type, void *at) {
    switch (type) {
    case VT_BSTR: SysFreeString(*(u16 **)at); return 0;
    case VT_LPSTR: case VT_LPWSTR: CoTaskMemFree(*(void **)at); return 0;
    case VT_CF: CoTaskMemFree(((ClipData *)at)->data); return 0;
    case VT_VARIANT: return PropVariantClear(at);
    default: return 0;
    }
}
static u32 copy_element(u16 type, void *to, const void *from) {
    switch (type) {
    case VT_BSTR: {
        const u16 *text = *(u16 *const *)from;
        u16 *copy = text ? SysAllocStringByteLen((const char *)text, SysStringByteLen(text)) : NULL;
        *(u16 **)to = copy;
        return text && !copy ? OOM : 0;
    }
    case VT_LPSTR: case VT_LPWSTR: return copy_text(to, *(void *const *)from, type == VT_LPWSTR);
    case VT_CF: return copy_clip(to, from);
    case VT_VARIANT: return PropVariantCopy(to, from);
    default: __builtin_memcpy(to, from, width(type)); return 0;
    }
}
static u32 copy_vector(PropVariant *to, const PropVariant *from) {
    u16 type = from->type & ~VT_VECTOR;
    u32 size = width(type), hr = 0;
    PropVariant copy = {.type = from->type};
    if (!size) return UNKNOWN_TYPE;
    if (from->list.items && from->list.count) {
        if (from->list.count > ((size_t)-1 >> 1) / size) return OOM;
        if (!(copy.list.items = CoTaskMemAlloc((size_t)size * from->list.count))) return OOM;
        for (u32 i = 0; i < from->list.count && !hr; ++i) {
            hr = copy_element(type, (char *)copy.list.items + (size_t)i * size, (const char *)from->list.items + (size_t)i * size);
            if (!hr) copy.list.count = i + 1;
        }
    }
    if (hr) PropVariantClear(&copy);
    else *to = copy;
    return hr;
}

u32 __stdcall PropVariantClear(PropVariant *v) {
    u32 hr = 0;
    if (!v) return 0;
    switch (v->type) {
    case VT_LPSTR: case VT_LPWSTR: case VT_CLSID: CoTaskMemFree(v->data); break;
    case VT_FILETIME: break;
    case VT_BLOB: case VT_BLOB_OBJECT: CoTaskMemFree(v->list.items); break;
    case VT_STREAM: case VT_STORAGE: case VT_STREAMED_OBJECT: case VT_STORED_OBJECT: release(v->data); break;
    case VT_CF:
        if (v->data) CoTaskMemFree(((ClipData *)v->data)->data);
        CoTaskMemFree(v->data);
        break;
    case VT_VERSIONED_STREAM:
        if (v->data) release(((VersionedStream *)v->data)->stream);
        CoTaskMemFree(v->data);
        break;
    default:
        if (!(v->type & VT_VECTOR)) {
            // Without a known type nobody knows what the value owns.
            hr = VariantClear((Variant *)v);
            return hr == 0x80020008u ? UNKNOWN_TYPE : hr;
        }
        u16 type = v->type & ~VT_VECTOR;
        u32 size = width(type);
        if (!size) return UNKNOWN_TYPE;
        for (u32 i = 0; v->list.items && i < v->list.count; ++i) {
            u32 bad = clear_element(type, (char *)v->list.items + (size_t)i * size);
            if (bad) hr = bad;
        }
        CoTaskMemFree(v->list.items);
    }
    *v = (PropVariant){0};
    return hr;
}

u32 __stdcall PropVariantCopy(PropVariant *to, const PropVariant *from) {
    if (!to || !from) return INVALID;
    PropVariant copy = *from;
    u32 hr = 0;
    switch (from->type) {
    case VT_LPSTR: case VT_LPWSTR: hr = copy_text(&copy.data, from->data, from->type == VT_LPWSTR); break;
    case VT_CLSID: hr = copy_block(&copy.data, from->data, 16); break;
    case VT_FILETIME: break;
    case VT_BLOB: case VT_BLOB_OBJECT: hr = copy_block(&copy.list.items, from->list.items, from->list.count); break;
    case VT_STREAM: case VT_STORAGE: case VT_STREAMED_OBJECT: case VT_STORED_OBJECT: hold(from->data); break;
    case VT_CF:
        hr = copy_block(&copy.data, from->data, sizeof(ClipData));
        if (!hr && copy.data && (hr = copy_clip(copy.data, from->data))) CoTaskMemFree(copy.data);
        break;
    case VT_VERSIONED_STREAM:
        hr = copy_block(&copy.data, from->data, sizeof(VersionedStream));
        if (!hr && copy.data) hold(((VersionedStream *)copy.data)->stream);
        break;
    default:
        if (from->type & VT_VECTOR) hr = copy_vector(&copy, from);
        else {
            Variant value = {0};
            hr = VariantCopy(&value, (const Variant *)from);
            if (hr == 0x80020008u) hr = UNKNOWN_TYPE;
            __builtin_memcpy(&copy, &value, sizeof copy);
        }
    }
    // The target is written like a new value, its old one is not released.
    *to = hr ? (PropVariant){0} : copy;
    return hr;
}

u32 WIN(FreePropVariantArray, 8) FreePropVariantArray(u32 count, PropVariant *list) {
    u32 hr = 0;
    if (!list && count) return UNKNOWN_TYPE;
    for (u32 i = 0; i < count; ++i) {
        u32 bad = PropVariantClear(list + i);
        if (bad) hr = bad;
    }
    return hr;
}
