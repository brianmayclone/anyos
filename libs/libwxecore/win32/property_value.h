// SPDX-License-Identifier: MIT
// Scalar IPropertyValueStatics and IPropertyValue, in WinRT metadata order.
// Only exact-type getters are supported. Numeric coercion is not implemented.
#pragma once
typedef struct {
    Object base;
    void *const *reference; // IReference<T> of the value's own type
    u32 type;
    union {
        void *string;
        u8 data[16];
    };
} Box;
typedef struct { float x, y; } Pair;
typedef struct { float x, y, w, h; } Bounds;
enum { BOX_STRING = 12, WRONG_TYPE = 0x80028ca0 };
static void *const *reference_methods(void);
// The identifiers are derived from the type names (RFC 4122 version 5).
static const struct { Guid id; u32 size; } references[] = {
    [1] = {{0xe5198cc8, 0x2873, 0x55f5, {0xb0, 0xa1, 0x84, 0xff, 0x9e, 0x4a, 0xad, 0x62}}, 1},
    [2] = {{0x6ec9e41b, 0x6709, 0x5647, {0x99, 0x18, 0xa1, 0x27, 0x01, 0x10, 0xfc, 0x4e}}, 2},
    [3] = {{0x5ab7d2c3, 0x6b62, 0x5e71, {0xa4, 0xb6, 0x2d, 0x49, 0xc4, 0xf2, 0x38, 0xfd}}, 2},
    [4] = {{0x548cefbd, 0xbc8a, 0x5fa0, {0x8d, 0xf2, 0x95, 0x74, 0x40, 0xfc, 0x8b, 0xf4}}, 4},
    [5] = {{0x513ef3af, 0xe784, 0x5325, {0xa9, 0x1e, 0x97, 0xc2, 0xb8, 0x11, 0x1c, 0xf3}}, 4},
    [6] = {{0x4dda9e24, 0xe69f, 0x5c6a, {0xa0, 0xa6, 0x93, 0x42, 0x73, 0x65, 0xaf, 0x2a}}, 8},
    [7] = {{0x6755e376, 0x53bb, 0x568b, {0xa1, 0x1d, 0x17, 0x23, 0x98, 0x68, 0x30, 0x9e}}, 8},
    [8] = {{0x719cc2ba, 0x3e76, 0x5def, {0x9f, 0x1a, 0x38, 0xd8, 0x5a, 0x14, 0x5e, 0xa8}}, 4},
    [9] = {{0x2f2d6c29, 0x5473, 0x5f3e, {0x92, 0xe7, 0x96, 0x57, 0x2b, 0xb9, 0x90, 0xe2}}, 8},
    [10] = {{0xfb393ef3, 0xbbac, 0x5bd5, {0x91, 0x44, 0x84, 0xf2, 0x35, 0x76, 0xf4, 0x15}}, 2},
    [11] = {{0x3c00fd60, 0x2950, 0x5939, {0xa2, 0x1a, 0x2d, 0x12, 0xc5, 0xa0, 0x1b, 0x8a}}, 1},
    [12] = {{0xfd416dfb, 0x2a07, 0x52eb, {0xaa, 0xe3, 0xdf, 0xce, 0x14, 0x11, 0x6c, 0x05}}, 0},
    [14] = {{0x5541d8a7, 0x497c, 0x5aa4, {0x86, 0xfc, 0x77, 0x13, 0xad, 0xbf, 0x2a, 0x2c}}, 8},
    [15] = {{0x604d0c4c, 0x91de, 0x5c2a, {0x93, 0x5f, 0x36, 0x2f, 0x13, 0xea, 0xf8, 0x00}}, 8},
    [16] = {{0x7d50f649, 0x632c, 0x51f9, {0x84, 0x9a, 0xee, 0x49, 0x42, 0x89, 0x33, 0xea}}, 16},
    [17] = {{0x84f14c22, 0xa00a, 0x5272, {0x8d, 0x3d, 0x82, 0x11, 0x2e, 0x66, 0xdf, 0x00}}, 8},
    [18] = {{0x61723086, 0x8e53, 0x5276, {0x9f, 0x36, 0x2a, 0x4b, 0xb9, 0x3e, 0x2b, 0x75}}, 8},
    [19] = {{0x80423f11, 0x054f, 0x5eac, {0xaf, 0xd3, 0x63, 0xb6, 0xce, 0x15, 0xe7, 0x7b}}, 16},
};
static Object *boxed_as(Box *b, const void *which) {
    if (b->type >= sizeof references / sizeof *references || !references[b->type].id.a ||
        __builtin_memcmp(which, &references[b->type].id, sizeof(Guid)))
        return NULL;
    return (Object *)&b->reference;
}

static void clear_box(Object *o) {
    Box *b = (Box *)o;
    if (b->type == BOX_STRING)
        WindowsDeleteString(b->string);
}
static u32 box_value(u32 type, const void *value, u32 size, void **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    Box *b = malloc(sizeof *b);
    if (!b)
        return NOMEM;
    b->base = (Object){methods(BOXED_VALUE), 1, BOXED_VALUE, NULL, NULL};
    b->reference = reference_methods();
    b->type = type;
    if (type == BOX_STRING) {
        u32 status = WindowsDuplicateString(*(void *const *)value, &b->string);
        if (status) {
            free(b);
            return status;
        }
    } else if (size) {
        __builtin_memcpy(b->data, value, size);
    }
    *out = b;
    return 0;
}
static u32 __stdcall box_empty(Object *o, void **out) {
    (void)o;
    return box_value(0, NULL, 0, out);
}
static u32 __stdcall box_type(Box *b, u32 *out) {
    if (!out)
        return POINTER;
    *out = b->type;
    return 0;
}
static u32 __stdcall box_numeric(Box *b, u8 *out) {
    if (!out)
        return POINTER;
    *out = b->type >= 1 && b->type <= 9;
    return 0;
}
static u32 __stdcall box_string(Object *o, void *value, void **out) {
    (void)o;
    return box_value(BOX_STRING, &value, sizeof value, out);
}
static u32 __stdcall unbox_string(Box *b, void **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    return b->type != BOX_STRING ? WRONG_TYPE : WindowsDuplicateString(b->string, out);
}

#define SCALAR(tag, number, T)                                                    \
    static u32 __stdcall box_##tag(Object *o, T value, void **out) {              \
        (void)o;                                                                 \
        return box_value(number, &value, sizeof value, out);                      \
    }                                                                            \
    static u32 __stdcall unbox_##tag(Box *b, T *out) {                            \
        if (!out) return POINTER;                                                \
        if (b->type != number) return WRONG_TYPE;                                 \
        __builtin_memcpy(out, b->data, sizeof(T));                                \
        return 0;                                                                \
    }
SCALAR(byte, 1, u8)
SCALAR(short, 2, int16_t)
SCALAR(ushort, 3, u16)
SCALAR(int, 4, int32_t)
SCALAR(uint, 5, u32)
SCALAR(long, 6, int64_t)
SCALAR(ulong, 7, uint64_t)
SCALAR(float, 8, float)
SCALAR(double, 9, double)
SCALAR(char, 10, u16)
SCALAR(bool, 11, u8)
SCALAR(guid, 16, Guid)
SCALAR(date, 14, int64_t)
SCALAR(span, 15, int64_t)
SCALAR(point, 17, Pair)
SCALAR(size, 18, Pair)
SCALAR(rect, 19, Bounds)
#undef SCALAR

static u32 __stdcall box_array(Object *o, u32 n, const void *values, void **out) {
    (void)o; (void)n; (void)values;
    if (!out) return POINTER;
    *out = NULL;
    return NOT_IMPL;
}
static u32 __stdcall unbox_array(Box *b, u32 *n, void **out) {
    (void)b;
    if (!n || !out) return POINTER;
    *n = 0;
    *out = NULL;
    return WRONG_TYPE;
}

// ---- IReference<T>: shares the identity and the count of the boxed value ----
#define BOXED(o) ((Object *)((u8 *)(o) - offsetof(Box, reference)))
static u32 __stdcall reference_query(void *o, const void *which, void **out) { return query(BOXED(o), which, out); }
static u32 __stdcall reference_retain(void *o) { return retain(BOXED(o)); }
static u32 __stdcall reference_release(void *o) { return release(BOXED(o)); }
static u32 __stdcall reference_interfaces(void *o, u32 *count, Guid **out) { return interfaces(BOXED(o), count, out); }
static u32 __stdcall reference_name(void *o, void **out) { return classname(BOXED(o), out); }
static u32 __stdcall reference_trust(void *o, u32 *out) { return trust(BOXED(o), out); }
static u32 __stdcall reference_value(void *o, void *out) {
    Box *b = (Box *)BOXED(o);
    if (!out) return POINTER;
    if (b->type == BOX_STRING) return unbox_string(b, out);
    __builtin_memcpy(out, b->data, references[b->type].size);
    return 0;
}
static void *const *reference_methods(void) {
    static void *const table[] = {reference_query, reference_retain, reference_release, reference_interfaces,
                                  reference_name, reference_trust, reference_value};
    return table;
}
#undef BOXED
