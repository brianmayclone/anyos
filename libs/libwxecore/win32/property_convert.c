// SPDX-License-Identifier: MIT
// Numbers, strings and the number of values in a PROPVARIANT.
#include "dispatcher.h"
#include "propvariant.h"
void *__stdcall CoTaskMemAlloc(size_t);

enum { INVALID = 0x80070057u, OOM = 0x8007000eu, MISMATCH = 0x80020005u, OVERFLOW = 0x80070216u };

// A whole number with its sign apart, so that all 64 bits remain.
typedef struct { uint64_t magnitude; int negative; } Whole;

static Whole signed_whole(int64_t v) {
    return v < 0 ? (Whole){0 - (uint64_t)v, 1} : (Whole){(uint64_t)v, 0};
}

// Decimal digits, or 0x and hexadecimal ones, with blanks around them.
static u32 parse(const void *text, int wide, Whole *out) {
    const uint8_t *narrow = text;
    const u16 *units = text;
    size_t at = 0;
#define UNIT(i) (wide ? units[i] : narrow[i])
    if (!text) return MISMATCH;
    while (UNIT(at) == ' ' || UNIT(at) == '\t') ++at;
    int negative = UNIT(at) == '-';
    if (negative || UNIT(at) == '+') ++at;
    unsigned base = 10;
    if (UNIT(at) == '0' && (UNIT(at + 1) | 32) == 'x') base = 16, at += 2;
    uint64_t value = 0;
    int digits = 0;
    for (;; ++at, ++digits) {
        u32 c = UNIT(at), low = c | 32;
        u32 digit = c >= '0' && c <= '9' ? c - '0' : low >= 'a' && low <= 'f' ? low - 'a' + 10 : 99;
        if (digit >= base) break;
        // Constants, because 32-bit code has no 64-bit division.
        uint64_t most = base == 16 ? UINT64_MAX / 16 : UINT64_MAX / 10;
        if (value > most || (value == most && base == 10 && digit > UINT64_MAX % 10)) return OVERFLOW;
        value = value * base + digit;
    }
    while (UNIT(at) == ' ' || UNIT(at) == '\t') ++at;
    if (!digits || UNIT(at)) return MISMATCH;
#undef UNIT
    *out = (Whole){value, negative && value};
    return 0;
}

static u32 whole(const PropVariant *v, Whole *out) {
    if (!v) return INVALID;
    switch (v->type) {
    case 0: *out = (Whole){0}; return 0; // VT_EMPTY
    case VT_I1: *out = signed_whole((int8_t)v->bits); return 0;
    case VT_I2: case VT_BOOL: *out = signed_whole((int16_t)v->bits); return 0;
    case VT_I4: case 22: *out = signed_whole((int32_t)v->bits); return 0; // VT_INT
    case 20: *out = signed_whole((int64_t)v->bits); return 0; // VT_I8
    case VT_UI1: *out = (Whole){(uint8_t)v->bits, 0}; return 0;
    case VT_UI2: *out = (Whole){(u16)v->bits, 0}; return 0;
    case VT_UI4: case 23: *out = (Whole){(u32)v->bits, 0}; return 0; // VT_UINT
    case 21: case VT_FILETIME: *out = (Whole){v->bits, 0}; return 0; // VT_UI8
    case VT_LPSTR: return parse(v->data, 0, out);
    case VT_LPWSTR: case VT_BSTR: return parse(v->data, 1, out);
    default: return MISMATCH;
    }
}

// The number if it lies between -below and above.
static u32 ranged(const PropVariant *v, uint64_t below, uint64_t above, uint64_t *out) {
    Whole n;
    u32 hr = whole(v, &n);
    if (hr) return hr;
    if (n.magnitude > (n.negative ? below : above)) return OVERFLOW;
    *out = n.negative ? 0 - n.magnitude : n.magnitude;
    return 0;
}

#define CONVERT(name, type, below, above) \
    u32 WIN(name, 8) name(const PropVariant *v, type *out) { \
        uint64_t value; \
        if (!out) return INVALID; \
        *out = 0; \
        u32 hr = ranged(v, below, above, &value); \
        if (!hr) *out = (type)value; \
        return hr; \
    }
CONVERT(PropVariantToInt32, int32_t, 0x80000000u, INT32_MAX)
CONVERT(PropVariantToUInt32, u32, 0, UINT32_MAX)
CONVERT(PropVariantToInt64, int64_t, (uint64_t)1 << 63, INT64_MAX)
CONVERT(PropVariantToUInt64, uint64_t, 0, UINT64_MAX)

u32 WIN(PropVariantGetElementCount, 4) PropVariantGetElementCount(const PropVariant *v) {
    if (!v || v->type <= 1) return 0; // VT_EMPTY, VT_NULL
    if (v->type & VT_VECTOR) return v->list.count;
    if (!(v->type & 0x2000)) return 1; // VT_ARRAY
    // SAFEARRAY: the dimensions, and one count and lower bound for each.
    const uint8_t *array = v->data;
    if (!array) return 0;
    const u32 *bounds = (const u32 *)(array + (sizeof(void *) == 8 ? 24 : 16));
    u32 count = 1;
    for (u32 i = 0; i < *(const u16 *)array; ++i) count *= bounds[i * 2];
    return count;
}

u32 WIN(PropVariantGetStringElem, 12) PropVariantGetStringElem(const PropVariant *v, u32 index, u16 **out) {
    if (!out) return INVALID;
    *out = NULL;
    if (!v) return INVALID;
    u16 type = v->type & (u16)~VT_VECTOR;
    if (type != VT_LPWSTR && type != VT_BSTR) return INVALID;
    if (index >= PropVariantGetElementCount(v)) return INVALID;
    const u16 *text = v->type & VT_VECTOR ? ((u16 *const *)v->list.items)[index] : v->data;
    size_t units = 0;
    while (text && text[units]) ++units;
    u16 *copy = CoTaskMemAlloc((units + 1) * 2);
    if (!copy) return OOM;
    for (size_t i = 0; i < units; ++i) copy[i] = text[i];
    copy[units] = 0;
    *out = copy;
    return 0;
}
