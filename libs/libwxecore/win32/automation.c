// SPDX-License-Identifier: MIT
// OLE Automation strings carry a byte count independent of embedded NULs.
// The linker exports the public names and the OLEAUT32 import ordinals.
#include "automation.h"
#ifdef _M_IX86
#include "typelib_registry.h"
#endif

extern void *malloc(size_t);
extern void free(void *);

#ifdef _M_IX86
// The library of the program itself needs no registration.
u32 __stdcall LoadRegTypeLib(const void *id, u16 major, u16 minor, u32 locale, void **out) {
    extern u32 wxe_load_type_library(const void *, u16, u16, void **);
    if (!out) return 0x80070057u; // E_INVALIDARG
    *out = NULL;
    if (!id) return 0x80070057u;
    u32 hr = wxe_load_type_library(id, major, minor, out);
    return hr ? wxe_load_registered_library(id, major, minor, locale, out) : 0;
}
#endif

#ifdef _WIN64
int _fltused = 0;
u32 __stdcall VarR8FromR4(float source, double *out) {
    if (!out) return 0x80070057u;
    *out = (double)source;
    return 0;
}
#endif

u16 *__stdcall SysAllocStringByteLen(const char *s, u32 bytes) {
    // An odd byte count needs padding before the aligned wide terminator.
    if (bytes > UINT32_MAX - 7)
        return NULL;
    u32 padded = (bytes + 1) & ~1u;
    u32 *base = malloc(6 + padded);
    if (!base)
        return NULL;
    *base = bytes;
    char *data = (char *)(base + 1);
    for (u32 i = 0; i < bytes; ++i)
        data[i] = s ? s[i] : 0;
    if (bytes != padded) data[bytes] = 0;
    data[padded] = data[padded + 1] = 0;
    return (u16 *)data;
}

u16 *__stdcall SysAllocStringLen(const u16 *s, u32 n) {
    if (n > (UINT32_MAX - 6) / 2)
        return NULL;
    return SysAllocStringByteLen((const char *)s, n * 2);
}

u16 *__stdcall SysAllocString(const u16 *s) {
    if (!s)
        return NULL;
    u32 n = 0;
    while (s[n])
        ++n;
    return SysAllocStringLen(s, n);
}

#ifdef _WIN64
int __stdcall SysReAllocString(u16 **dest, const u16 *source) {
    u16 *next = SysAllocString(source);
    if (!dest || (source && !next)) return 0;
    SysFreeString(*dest);
    *dest = next;
    return 1;
}
#endif

void __stdcall SysFreeString(u16 *s) {
    if (s)
        free((u32 *)s - 1);
}
int __stdcall SysReAllocStringLen(u16 **dest, const u16 *source, u32 length) {
    if (!dest) return 0;
    // The source may point into the old BSTR. Keep it alive until copied.
    u16 *next = SysAllocStringLen(source, length);
    if (!next) return 0;
    SysFreeString(*dest);
    *dest = next;
    return 1;
}

u32 __stdcall SysStringByteLen(const u16 *s) { return s ? ((const u32 *)s)[-1] : 0; }
u32 __stdcall SysStringLen(const u16 *s) { return SysStringByteLen(s) / 2; }

void __stdcall VariantInit(Variant *value) {
    if (value)
        *value = (Variant){0};
}

enum {
    AUTO_INVALID = 0x80070057u, AUTO_OOM = 0x8007000eu,
    AUTO_TYPE = 0x80020005u, AUTO_BAD_TAG = 0x80020008u, AUTO_OVERFLOW = 0x8002000au
};

static int auto_valid_type(u16 tag);
#include "record_info.h"
#include "safearray.h"

static int auto_valid_type(u16 tag) {
    u16 type = tag & ~VT_BYREF;
    if (type & VT_ARRAY) type &= ~VT_ARRAY;
    else if (type != VT_RECORD) return (type <= 14 || (type >= 16 && type <= 23)) &&
           (type != VT_VARIANT || (tag & VT_BYREF));
    return type == VT_RECORD || sa_width(type) != 0;
}

u32 __stdcall VariantClear(Variant *value) {
    if (!value) return AUTO_INVALID;
    if (!auto_valid_type(value->type)) return AUTO_BAD_TAG;
    u16 type = value->type & ~VT_BYREF;
    if ((value->type & (VT_ARRAY | VT_BYREF)) == VT_ARRAY) {
        u32 hr = SafeArrayDestroy(value->object);
        if (hr) return hr;
    }
    if (!(value->type & VT_BYREF)) {
        if (type == VT_BSTR)
            SysFreeString(value->string);
        if ((type == VT_UNKNOWN || type == VT_DISPATCH) && value->object) {
            typedef u32(__stdcall *Release)(void *);
            const Release *vt = *(const Release **)value->object;
            vt[2](value->object);
        }
        if (type == VT_RECORD && value->record.info) {
            RecordInfo *info = value->record.info;
            if (value->record.record) info->vt->destroy(info, value->record.record);
            info->vt->release(info);
        }
    }
    VariantInit(value);
    return 0;
}

// Build an independent value before clearing the destination. Source and
// destination can alias, including through a BYREF pointer into the latter.
static u32 replace_variant(Variant *dest, Variant value) {
    u32 hr = VariantClear(dest);
    if (hr)
        VariantClear(&value);
    else
        *dest = value;
    return hr;
}

u32 __stdcall VariantCopy(Variant *dest, const Variant *src) {
    if (!dest || !src)
        return AUTO_INVALID;
    if (!auto_valid_type(src->type)) return AUTO_BAD_TAG;
    if (dest == src)
        return 0;
    Variant copy = *src;
    if ((src->type & (VT_ARRAY | VT_BYREF)) == VT_ARRAY) {
        SafeArray *array = NULL;
        u32 hr = SafeArrayCopy(src->object, &array);
        if (hr) return hr;
        copy.object = array;
    }
    if (src->type == VT_BSTR && src->string) {
        // Counted BSTRs may contain NULs or have an odd byte length.
        copy.string = SysAllocStringByteLen((const char *)src->string, SysStringByteLen(src->string));
        if (!copy.string)
            return AUTO_OOM;
    } else if ((src->type == VT_UNKNOWN || src->type == VT_DISPATCH) && src->object) {
        typedef u32(__stdcall *AddRef)(void *);
        const AddRef *vt = *(const AddRef **)src->object;
        vt[1](src->object);
    } else if (src->type == VT_RECORD) {
        RecordInfo *info = src->record.info;
        if (!info) return AUTO_INVALID;
        copy.record.record = NULL;
        u32 hr = src->record.record ? info->vt->create_copy(info, src->record.record, &copy.record.record) : 0;
        if (hr) return hr;
        info->vt->add(info);
    }
    return replace_variant(dest, copy);
}

static u32 dereference(Variant *value) {
    for (u32 depth = 0; value->type & VT_BYREF; ++depth) {
        const void *ptr = value->object;
        if (!ptr || depth >= 8)
            return AUTO_INVALID;
        u16 tag = value->type & ~VT_BYREF;
        if (tag == VT_VARIANT) {
            *value = *(const Variant *)ptr;
            continue;
        }
        if (tag == VT_RECORD) { // data and description stay where they are
            value->type = tag;
            continue;
        }
        u32 size;
        switch (tag) {
        case VT_I1: case VT_UI1: size = 1; break;
        case VT_BOOL: case VT_I2: case VT_UI2: size = 2; break;
        case VT_I4: case VT_UI4: case VT_INT: case VT_UINT: size = 4; break;
        case VT_BSTR: case VT_UNKNOWN: case VT_DISPATCH: size = sizeof(void *); break;
        case 4: case 10: size = 4; break; // R4, ERROR
        case 5: case 6: case 7: case 20: case 21: size = 8; break; // R8, CY, DATE, I8, UI8
        default:
            if ((tag & VT_ARRAY) && auto_valid_type(tag)) { size = sizeof(void *); break; }
            return AUTO_TYPE;
        }
        *value = (Variant){.type = tag};
        for (u32 i = 0; i < size; ++i)
            ((uint8_t *)&value->bits)[i] = ((const uint8_t *)ptr)[i];
    }
    return 0;
}

static int automation_space(u16 c) { return c == 32 || (c >= 9 && c <= 13); }
static int word_is(const u16 *s, u32 len, const char *word) {
    for (u32 i = 0; i < len; ++i)
        if (!word[i] || (s[i] | 32) != (u16)word[i])
            return 0;
    return !word[len];
}

static u32 read_number(const Variant *v, u16 target, int64_t *out) {
    switch (v->type) {
    case VT_EMPTY: *out = 0; return 0;
    case VT_BOOL: *out = v->boolean ? -1 : 0; return 0;
    case VT_I1: *out = (int8_t)v->bits; return 0;
    case VT_UI1: *out = (uint8_t)v->bits; return 0;
    case VT_I2: *out = (int16_t)v->bits; return 0;
    case VT_UI2: *out = (u16)v->bits; return 0;
    case VT_INT: case VT_I4: *out = v->number; return 0;
    case VT_UINT: case VT_UI4: *out = (u32)v->bits; return 0;
    case VT_BSTR: break;
    default: return AUTO_TYPE;
    }
    if (SysStringByteLen(v->string) & 1)
        return AUTO_TYPE;
    u32 len = SysStringLen(v->string);
    const u16 *s = v->string;
    while (len && automation_space(*s)) {
        ++s;
        --len;
    }
    while (len && automation_space(s[len - 1]))
        --len;
    if (target == VT_BOOL && (word_is(s, len, "true") || word_is(s, len, "false"))) {
        *out = len == 4 ? -1 : 0;
        return 0;
    }
    int negative = len && *s == '-';
    if (len && (*s == '+' || negative)) {
        ++s;
        --len;
    }
    if (!len)
        return AUTO_TYPE;
    u32 number = 0;
    for (u32 i = 0; i < len; ++i) {
        u32 digit = s[i] - '0';
        if (digit > 9)
            return AUTO_TYPE;
        if (number > (UINT32_MAX - digit) / 10)
            return AUTO_OVERFLOW;
        number = number * 10 + digit;
    }
    *out = negative ? -(int64_t)number : number;
    return 0;
}

// Locale-independent integral conversions. Win64 adds floating-point, date
// and default-property coercions around this function, see automation64.c.
#ifdef _WIN64
#define VariantChangeType WxeVariantChange
#endif
u32 __stdcall VariantChangeType(Variant *dest, const Variant *src, u16 flags, u16 target) {
    if (!dest || !src)
        return AUTO_INVALID;
    if (target > VT_UINT || target == VT_VARIANT || target == 15)
        return AUTO_BAD_TAG;
    Variant v = *src;
    u32 hr = dereference(&v);
    if (hr)
        return hr;
    if (v.type == target)
        return VariantCopy(dest, &v);
    Variant result = {.type = target};
    if (target == VT_EMPTY || target == VT_NULL)
        return replace_variant(dest, result);
    if ((v.type == VT_DISPATCH && target == VT_UNKNOWN) || (v.type == VT_UNKNOWN && target == VT_DISPATCH)) {
        // An object converts by asking it for the other interface.
        const u32 id[4] = {target == VT_DISPATCH ? 0x20400 : 0, 0, 0xc0, 0x46000000};
        typedef u32 (__stdcall *Query)(void *, const u32 *, void **);
        if (v.object && ((*(Query **)v.object)[0](v.object, id, &result.object) >> 31))
            return AUTO_TYPE;
        return replace_variant(dest, result);
    }
    int64_t number;
    hr = read_number(&v, target, &number);
    if (hr)
        return hr;
    if (target == VT_BSTR) {
        if (v.type == VT_EMPTY)
            result.string = SysAllocStringLen(NULL, 0);
        else if (v.type == VT_BOOL && (flags & 2)) // VARIANT_ALPHABOOL
            result.string = SysAllocString(number ? L"True" : L"False");
        else {
            u16 digits[11];
            u32 pos = 11, magnitude = (u32)(number < 0 ? -number : number);
            do {
                digits[--pos] = '0' + magnitude % 10;
                magnitude /= 10;
            } while (magnitude);
            if (number < 0)
                digits[--pos] = '-';
            result.string = SysAllocStringLen(digits + pos, 11 - pos);
        }
        if (!result.string)
            return AUTO_OOM;
    } else if (target == VT_BOOL)
        result.boolean = number ? -1 : 0;
    else {
        int64_t min = 0, max;
        switch (target) {
        case VT_I1: min = INT8_MIN; max = INT8_MAX; break;
        case VT_UI1: max = UINT8_MAX; break;
        case VT_I2: min = INT16_MIN; max = INT16_MAX; break;
        case VT_UI2: max = UINT16_MAX; break;
        case VT_INT: case VT_I4: min = INT32_MIN; max = INT32_MAX; break;
        case VT_UINT: case VT_UI4: max = UINT32_MAX; break;
        default: return AUTO_TYPE;
        }
        if (v.type == VT_BOOL && number && !min)
            number = max;
        if (number < min || number > max)
            return AUTO_OVERFLOW;
        result.bits = (uint64_t)number;
    }
    return replace_variant(dest, result);
}

#ifndef _WIN64
// Both entry points support the same locale-independent subset. Keep the
// LCID argument in the ABI so flags and target are read from the right slots.
u32 __stdcall VariantChangeTypeEx(Variant *dest, const Variant *src, u32 lcid,
                                  u16 flags, u16 target) {
    (void)lcid;
    return VariantChangeType(dest, src, flags, target);
}
#endif

u32 __stdcall VariantCopyInd(Variant *dest, const Variant *src) {
    if (!dest || !src) return AUTO_INVALID;
    if (!(src->type & VT_BYREF)) return VariantCopy(dest, src);
    Variant value = *src;
    u32 hr = dereference(&value);
    return hr ? hr : VariantCopy(dest, &value);
}

typedef struct {
    const Variant *args;
    const u32 *ids;
    u32 count, named;
} AutoParams;

u32 __stdcall DispGetParam(const AutoParams *p, u32 position, u16 type, Variant *out, u32 *error) {
    if (!p || !out || p->named > p->count || (p->count && !p->args) ||
        (p->named && !p->ids) || p->count > SIZE_MAX / sizeof(Variant)) return AUTO_INVALID;
    // Named arguments occupy the front. Positional arguments run backwards.
    u32 index;
    if (position < p->count) index = p->count - 1 - position;
    else {
        for (index = 0; index < p->named; ++index)
            if (p->ids[index] == position) break;
        if (index == p->named) return 0x80020004u; // DISP_E_PARAMNOTFOUND
    }
    u32 hr = VariantChangeType(out, p->args + index, 0, type);
    if (hr && error) *error = index;
    return hr;
}

// Numbers in text, for programs that do not hold it in a BSTR
u32 __stdcall VarUI4FromStr(const u16 *text, u32 lcid, u32 flags, u32 *out) {
    (void)lcid, (void)flags;
    if (!out) return AUTO_INVALID;
    if (!text) return 0x80020005u; // DISP_E_TYPEMISMATCH
    Variant from = {.type = VT_BSTR}, to = {0};
    if (!(from.string = SysAllocString(text))) return 0x8007000eu;
    u32 hr = VariantChangeType(&to, &from, 0, VT_UI4);
    if (!hr) *out = (u32)to.bits;
    SysFreeString(from.string);
    return hr;
}
#ifdef _M_IX86
#include "system_time.h"
int __stdcall GetDateFormatW(u32, u32, const SystemTime *, const u16 *, u16 *, int);
int __stdcall GetTimeFormatW(u32, u32, const SystemTime *, const u16 *, u16 *, int);
#define OLE_TIME(name, bytes) int __stdcall name
#include "variant_time.h"
u32 __stdcall VarBstrFromDate(double date, u32 lcid, u32 flags, u16 **out) {
    return date_bstr(date, lcid, flags, out);
}
int __stdcall CompareStringW(u32, u32, const u16 *, int, const u16 *, int);
#include "ole_font32.h"
u32 __stdcall VarBstrCat(const u16 *a, const u16 *b, u16 **out) {
    if (!out) return AUTO_INVALID;
    u32 n = SysStringByteLen(a), m = SysStringByteLen(b);
    u16 *s = SysAllocStringByteLen(NULL, n + m);
    if (!s) return 0x8007000eu;
    if (n) __builtin_memcpy(s, a, n);
    if (m) __builtin_memcpy((char *)s + n, b, m);
    *out = s;
    return 0;
}
u32 __stdcall VarBstrCmp(const u16 *a, const u16 *b, u32 lcid, u32 flags) {
    u32 n = SysStringLen(a), m = SysStringLen(b);
    if (!n || !m) return n == m ? 1 : n ? 2 : 0; // VARCMP_EQ, GT, LT
    int order = CompareStringW(lcid ? lcid : 0x400, flags, a, (int)n, b, (int)m);
    return order ? (u32)order - 1 : AUTO_INVALID;
}
#define SHARE(name, bytes) __pragma(comment(linker, "/export:" #name "=_" #name "@" #bytes))
SHARE(VarBstrFromDate, 20) SHARE(OleCreateFontIndirect, 12)
SHARE(VarUI4FromStr, 16) SHARE(VarBstrCat, 12) SHARE(VarBstrCmp, 16)
SHARE(VariantTimeToSystemTime, 12) SHARE(SystemTimeToVariantTime, 8)
SHARE(SafeArrayGetElemsize, 4) SHARE(SafeArrayGetVartype, 8) SHARE(SafeArrayLock, 4) SHARE(SafeArrayUnlock, 4)
SHARE(SafeArrayAccessData, 8) SHARE(SafeArrayUnaccessData, 4) SHARE(SafeArrayPtrOfIndex, 12)
SHARE(SafeArrayAllocDescriptorEx, 12) SHARE(SafeArraySetIID, 8) SHARE(SafeArrayGetIID, 8) SHARE(SafeArrayCopyData, 8)
SHARE(SafeArrayCreateVectorEx, 16) SHARE(SafeArrayGetRecordInfo, 8) SHARE(SafeArraySetRecordInfo, 8) SHARE(SafeArrayCreateEx, 16) SHARE(SafeArrayDestroyDescriptor, 4)
SHARE(SafeArrayCreateVector, 12) SHARE(SafeArrayDestroyData, 4) SHARE(SafeArrayAllocData, 4)
#endif
#include "create_error.h"
