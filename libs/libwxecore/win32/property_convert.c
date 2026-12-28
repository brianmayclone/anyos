// SPDX-License-Identifier: MIT
// Numbers, strings and the number of values in a PROPVARIANT.
#include "dispatcher.h"
#include "propvariant.h"
void *__stdcall CoTaskMemAlloc(size_t);
void __stdcall CoTaskMemFree(void *);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int __stdcall CompareStringW(u32, u32, const u16 *, int, const u16 *, int);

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

// ---- values from what a program has ----
static u32 copy_bytes(void **out, const void *from, size_t bytes, size_t zeros) {
    char *copy = CoTaskMemAlloc(bytes + zeros ? bytes + zeros : 1);
    if (!copy) return OOM;
    if (bytes) __builtin_memcpy(copy, from, bytes);
    __builtin_memset(copy + bytes, 0, zeros);
    *out = copy;
    return 0;
}
static size_t units_of(const u16 *text) {
    size_t n = 0;
    while (text[n]) ++n;
    return n;
}
u32 WIN(InitPropVariantFromBuffer, 12) InitPropVariantFromBuffer(const void *data, u32 bytes, PropVariant *out) {
    if (!out) return INVALID;
    *out = (PropVariant){0};
    if (!data && bytes) return INVALID;
    PropVariant v = {.type = VT_VECTOR | VT_UI1, .list = {bytes, NULL}};
    u32 hr = copy_bytes(&v.list.items, data, bytes, 0);
    if (!hr) *out = v;
    return hr;
}
u32 WIN(InitPropVariantFromFileTime, 8) InitPropVariantFromFileTime(const void *time, PropVariant *out) {
    if (!out) return INVALID;
    *out = (PropVariant){0};
    if (!time) return INVALID;
    out->type = VT_FILETIME;
    __builtin_memcpy(&out->bits, time, 8);
    return 0;
}
u32 WIN(InitPropVariantFromStringVector, 12)
InitPropVariantFromStringVector(const u16 *const *list, u32 count, PropVariant *out) {
    if (!out) return INVALID;
    *out = (PropVariant){0};
    if (!list && count) return INVALID;
    if (count > INT32_MAX / sizeof(void *)) return OOM;
    void **copy = CoTaskMemAlloc(count ? count * sizeof *copy : 1);
    if (!copy) return OOM;
    for (u32 i = 0; i < count; ++i) {
        u32 hr = list[i] ? copy_bytes(copy + i, list[i], units_of(list[i]) * 2, 2) : INVALID;
        if (!hr) continue;
        while (i) CoTaskMemFree(copy[--i]);
        CoTaskMemFree(copy);
        return hr;
    }
    out->type = VT_VECTOR | VT_LPWSTR;
    out->list.count = count, out->list.items = copy;
    return 0;
}

// The text of a value; the caller frees *own. Lists and objects have none.
static u32 text_of(const PropVariant *v, const u16 **text, u16 **own, u16 digits[24]) {
    *own = NULL;
    if (v->type == VT_LPWSTR || v->type == VT_BSTR) return *text = v->data ? v->data : L"", 0;
    if (!v->type) return *text = L"", 0;
    if (v->type == VT_LPSTR) {
        int n = v->data ? MultiByteToWideChar(0, 0, v->data, -1, NULL, 0) : 0;
        if (!n) return *text = L"", 0;
        if (!(*own = CoTaskMemAlloc((size_t)n * 2))) return OOM;
        MultiByteToWideChar(0, 0, v->data, -1, *own, n);
        return *text = *own, 0;
    }
    Whole n;
    u32 hr = v->type == VT_FILETIME ? MISMATCH : whole(v, &n);
    if (hr) return hr;
    u16 *at = digits + 23;
    *at = 0;
    // Long division by ten, because 32-bit code has no 64-bit division.
    u32 high = (u32)(n.magnitude >> 32), low = (u32)n.magnitude;
    do {
        u32 rest = high % 10, middle = rest << 16 | low >> 16;
        high /= 10;
        u32 last = (middle % 10) << 16 | (low & 0xffff);
        low = (middle / 10) << 16 | last / 10;
        *--at = (u16)('0' + last % 10);
    } while (high || low);
    if (n.negative) *--at = '-';
    return *text = at, 0;
}
u32 WIN(PropVariantToBSTR, 8) PropVariantToBSTR(const PropVariant *v, u16 **out) {
    const u16 *text;
    u16 *own, digits[24];
    if (!out) return INVALID;
    *out = NULL;
    if (!v) return INVALID;
    u32 hr = text_of(v, &text, &own, digits);
    if (hr) return hr;
    *out = SysAllocStringByteLen((const char *)text, (u32)units_of(text) * 2);
    CoTaskMemFree(own);
    return *out ? 0 : OOM;
}

// ---- order ----
static int number_order(Whole a, Whole b) {
    if (a.negative != b.negative) return a.negative ? -1 : 1;
    int order = a.magnitude < b.magnitude ? -1 : a.magnitude > b.magnitude;
    return a.negative ? -order : order;
}
// The bits of floating point numbers in an order that whole numbers have.
static int64_t sortable(const PropVariant *v) {
    if (v->type == 4) {
        int32_t bits = (int32_t)v->bits;
        return bits < 0 ? (int64_t)INT32_MIN - bits : bits;
    }
    int64_t bits = (int64_t)v->bits;
    return bits < 0 ? INT64_MIN - bits : bits;
}
static int is_text(const PropVariant *v) { return v->type == VT_LPSTR || v->type == VT_LPWSTR || v->type == VT_BSTR; }
static int text_order(const PropVariant *a, const PropVariant *b, u32 flags) {
    enum { EXACT = 4, EXACT_CASELESS = 0x10, CASELESS = 8, DIGITS = 0x20 };
    const u16 *x, *y;
    u16 *own_x, *own_y = NULL, dx[24], dy[24];
    int order = 0;
    if (!text_of(a, &x, &own_x, dx) && !text_of(b, &y, &own_y, dy)) {
        if (flags & EXACT) {
            while (*x && *x == *y) ++x, ++y;
            order = *x < *y ? -1 : *x > *y;
        } else {
            u32 how = (flags & (CASELESS | EXACT_CASELESS) ? 1 : 0) | (flags & DIGITS ? 8 : 0);
            order = CompareStringW(0x400, how, x, -1, y, -1) - 2;
        }
    }
    CoTaskMemFree(own_x);
    CoTaskMemFree(own_y);
    return order;
}
// Values of kinds that have no common order are different: 1.
int WIN(PropVariantCompareEx, 16) PropVariantCompareEx(const PropVariant *a, const PropVariant *b, u32 unit, u32 flags) {
    (void)unit;
    if (!a || !b) return a ? 1 : b ? -1 : 0;
    int no_a = a->type <= 1, no_b = b->type <= 1;
    if (no_a || no_b) {
        int order = no_a == no_b ? 0 : no_a ? -1 : 1;
        return flags & 1 ? -order : order; // PVCF_TREATEMPTYASGREATERTHAN
    }
    if (a->type == b->type && (a->type == 4 || a->type == 5 || a->type == 7)) { // VT_R4, VT_R8, VT_DATE
        int64_t x = sortable(a), y = sortable(b);
        return x < y ? -1 : x > y;
    }
    if (a->type == VT_CLSID && b->type == VT_CLSID) {
        int order = a->data && b->data ? __builtin_memcmp(a->data, b->data, 16) : a->data != b->data;
        return order < 0 ? -1 : order > 0;
    }
    if (is_text(a) && is_text(b)) return text_order(a, b, flags);
    Whole x, y;
    return whole(a, &x) || whole(b, &y) ? 1 : number_order(x, y);
}
