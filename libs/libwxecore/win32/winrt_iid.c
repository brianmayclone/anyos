// SPDX-License-Identifier: MIT
// Interface ids of parameterized Windows Runtime types (roparameterizediid.h),
// for PE32 and PE32+. The type system defines them as a name-based UUID of
// version 5 over the type's signature.
#include "dispatcher.h"
#include <bearssl.h>

typedef uint8_t u8;
typedef struct {
    u32 a;
    u16 b, c;
    u8 d[8];
} Guid;
extern void *memcpy(void *, const void *, size_t);
DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT void *__stdcall HeapReAlloc(uintptr_t, u32, void *, size_t);
DISPATCH_IMPORT int __stdcall HeapFree(uintptr_t, u32, void *);

enum { INVALID = 0x80070057, POINTER = 0x80004003, UNEXPECTED = 0x8000ffff, NO_MEMORY = 0x8007000e };
enum { DEPTH = 32, MAX_SIGNATURE = 65536 };

// Neither class derives from IUnknown.
typedef struct Builder Builder;
typedef struct Locator Locator;
struct Locator {
    const struct { u32 (__stdcall *locate)(const Locator *, const u16 *, Builder *); } *table;
};
typedef struct {
    char *text;
    u32 length, capacity;
} Signature;
typedef struct {
    const u16 *const *names;
    u32 count, used;
} Names;
struct Builder {
    const void *const *table;
    Signature *out;
    Names *names;
    const Locator *locator;
    u32 depth, calls;
};

static u32 put(Signature *s, const char *text, u32 n) {
    if (n > MAX_SIGNATURE - s->length) return INVALID;
    if (s->length + n >= s->capacity) {
        u32 size = 2 * (s->length + n) + 64;
        char *next = s->text ? HeapReAlloc(GetProcessHeap(), 0, s->text, size) : HeapAlloc(GetProcessHeap(), 0, size);
        if (!next) return NO_MEMORY;
        s->text = next;
        s->capacity = size;
    }
    memcpy(s->text + s->length, text, n);
    s->text[s->length += n] = 0;
    return 0;
}
static u32 puts(Signature *s, const char *text) {
    u32 n = 0;
    while (text[n]) ++n;
    return put(s, text, n);
}
static u32 put_name(Signature *s, const u16 *name) {
    u32 hr = name && *name ? 0 : INVALID;
    while (!hr && *name) {
        u32 c = *name++, n = 0;
        char out[4];
        if (c >= 0xd800 && c < 0xe000) {
            if (c >= 0xdc00 || *name < 0xdc00 || *name >= 0xe000) return INVALID;
            c = 0x10000 + ((c - 0xd800) << 10) + (*name++ - 0xdc00u);
        }
        if (c < 0x80) out[n++] = (char)c;
        else {
            if (c < 0x800) out[n++] = (char)(0xc0 | c >> 6);
            else {
                if (c < 0x10000) out[n++] = (char)(0xe0 | c >> 12);
                else {
                    out[n++] = (char)(0xf0 | c >> 18);
                    out[n++] = (char)(0x80 | (c >> 12 & 63));
                }
                out[n++] = (char)(0x80 | (c >> 6 & 63));
            }
            out[n++] = (char)(0x80 | (c & 63));
        }
        hr = put(s, out, n);
    }
    return hr;
}
static u32 put_guid(Signature *s, const Guid *g) {
    static const u8 order[] = {3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15};
    char out[38];
    u32 n = 0;
    out[n++] = '{';
    for (u32 i = 0; i < 16; ++i) {
        u8 b = ((const u8 *)g)[order[i]];
        if (i == 4 || i == 6 || i == 8 || i == 10) out[n++] = '-';
        out[n++] = "0123456789abcdef"[b >> 4];
        out[n++] = "0123456789abcdef"[b & 15];
    }
    out[n++] = '}';
    return put(s, out, n);
}

static int same(const u16 *a, const char *b) {
    while (*b && *a == (u8)*b) ++a, ++b;
    return !*b && !*a;
}
static const char *basic(const u16 *name) {
    static const char *const table[][2] = {
        {"UInt8", "u1"}, {"Int16", "i2"}, {"UInt16", "u2"}, {"Int32", "i4"}, {"UInt32", "u4"},
        {"Int64", "i8"}, {"UInt64", "u8"}, {"Single", "f4"}, {"Double", "f8"}, {"Boolean", "b1"},
        {"Char16", "c2"}, {"String", "string"}, {"Guid", "g16"}, {"Object", "cinterface(IInspectable)"},
    };
    for (u32 i = 0; i < sizeof table / sizeof *table; ++i)
        if (same(name, table[i][0])) return table[i][1];
    return NULL;
}

static const void *const builder_table[10];
// Append the type that starts at the next name, with all its arguments.
static u32 type(Signature *out, Names *names, const Locator *locator, u32 depth) {
    if (depth == DEPTH || names->used == names->count || !names->names[names->used]) return INVALID;
    const u16 *name = names->names[names->used++];
    const char *known = basic(name);
    if (known) return puts(out, known);
    Builder b = {builder_table, out, names, locator, depth + 1, 0};
    u32 hr = locator->table->locate(locator, name, &b);
    return hr >> 31 ? hr : b.calls == 1 ? 0 : UNEXPECTED;
}
// A complete type of its own, such as the default interface of a class.
static u32 whole(Builder *b, u32 count, const u16 *const *list) {
    Names names = {list, count, 0};
    if (!list) return POINTER;
    u32 hr = type(b->out, &names, b->locator, b->depth);
    return hr ? hr : names.used == count ? 0 : INVALID;
}
static u32 begin(Builder *b, const char *kind) { return b->calls++ ? UNEXPECTED : puts(b->out, kind); }
#define TRY(x) do { u32 hr_ = (x); if (hr_) return hr_; } while (0)

static u32 __stdcall set_interface(Builder *b, Guid iid) {
    TRY(begin(b, ""));
    return put_guid(b->out, &iid);
}
static u32 __stdcall set_delegate(Builder *b, Guid iid) {
    TRY(begin(b, "delegate("));
    TRY(put_guid(b->out, &iid));
    return puts(b->out, ")");
}
static u32 with_default(Builder *b, const char *kind, const u16 *name, u32 count, const u16 *const *list, const Guid *iid) {
    TRY(begin(b, kind));
    TRY(put_name(b->out, name));
    TRY(puts(b->out, ";"));
    TRY(iid ? put_guid(b->out, iid) : whole(b, count, list));
    return puts(b->out, ")");
}
static u32 __stdcall set_group(Builder *b, const u16 *name, const u16 *base, const Guid *iid) {
    return with_default(b, "ig(", name, 1, &base, iid);
}
static u32 __stdcall set_group_parameterized(Builder *b, const u16 *name, u32 count, const u16 *const *list) {
    return with_default(b, "ig(", name, count, list, NULL);
}
static u32 __stdcall set_class(Builder *b, const u16 *name, const u16 *base, const Guid *iid) {
    return with_default(b, "rc(", name, 1, &base, iid);
}
static u32 __stdcall set_class_parameterized(Builder *b, const u16 *name, u32 count, const u16 *const *list) {
    return with_default(b, "rc(", name, count, list, NULL);
}
static u32 __stdcall set_struct(Builder *b, const u16 *name, u32 count, const u16 *const *fields) {
    if (!count) return INVALID;
    if (!fields) return POINTER;
    TRY(begin(b, "struct("));
    TRY(put_name(b->out, name));
    for (u32 i = 0; i < count; ++i) {
        TRY(puts(b->out, ";"));
        TRY(whole(b, 1, fields + i));
    }
    return puts(b->out, ")");
}
static u32 __stdcall set_enum(Builder *b, const u16 *name, const u16 *base) {
    if (!base || (!same(base, "Int32") && !same(base, "UInt32"))) return INVALID;
    TRY(begin(b, "enum("));
    TRY(put_name(b->out, name));
    TRY(puts(b->out, ";"));
    TRY(puts(b->out, basic(base)));
    return puts(b->out, ")");
}
// The arguments are the names that follow in the caller's list.
static u32 __stdcall set_parameterized(Builder *b, Guid iid, u32 count) {
    if (!count) return INVALID;
    TRY(begin(b, "pinterface("));
    TRY(put_guid(b->out, &iid));
    for (u32 i = 0; i < count; ++i) {
        TRY(puts(b->out, ";"));
        TRY(type(b->out, b->names, b->locator, b->depth));
    }
    return puts(b->out, ")");
}
static const void *const builder_table[10] = {
    set_interface, set_delegate, set_group, set_group_parameterized, set_class, set_class_parameterized,
    set_struct, set_enum, set_parameterized, set_parameterized,
};

int WIN(RoFreeParameterizedTypeExtra, 4) RoFreeParameterizedTypeExtra(char *extra) {
    return extra ? HeapFree(GetProcessHeap(), 0, extra) : 0;
}
typedef const char *Text;
Text WIN(RoParameterizedTypeExtraGetTypeSignature, 4) RoParameterizedTypeExtraGetTypeSignature(const char *extra) {
    return extra;
}
u32 WIN(RoGetParameterizedTypeInstanceIID, 20)
RoGetParameterizedTypeInstanceIID(u32 count, const u16 *const *list, const Locator *locator, Guid *iid, char **extra) {
    // 11f47ad5-7b73-42c0-abae-878b1e16adee in network byte order
    static const u8 space[16] = {0x11, 0xf4, 0x7a, 0xd5, 0x7b, 0x73, 0x42, 0xc0,
                                 0xab, 0xae, 0x87, 0x8b, 0x1e, 0x16, 0xad, 0xee};
    if (extra) *extra = NULL;
    if (!list || !locator || !iid) return POINTER;
    Signature text = {0};
    Names names = {list, count, 0};
    u32 hr = type(&text, &names, locator, 0);
    if (!hr && names.used != count) hr = INVALID;
    if (hr) {
        RoFreeParameterizedTypeExtra(text.text);
        return hr;
    }
    u8 h[20];
    br_sha1_context ctx;
    br_sha1_init(&ctx);
    br_sha1_update(&ctx, space, sizeof space);
    br_sha1_update(&ctx, text.text, text.length);
    br_sha1_out(&ctx, h);
    iid->a = (u32)h[0] << 24 | (u32)h[1] << 16 | (u32)h[2] << 8 | h[3];
    iid->b = (u16)(h[4] << 8 | h[5]);
    iid->c = (u16)((h[6] & 15) << 8 | h[7] | 0x5000);
    memcpy(iid->d, h + 8, 8);
    iid->d[0] = (u8)((iid->d[0] & 0x3f) | 0x80);
    if (extra) *extra = text.text;
    else RoFreeParameterizedTypeExtra(text.text);
    return 0;
}
