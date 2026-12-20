// SPDX-License-Identifier: MIT
// Scalar IPropertyValueStatics and IPropertyValue, in WinRT metadata order.
// Only exact-type getters are supported. Numeric coercion is not implemented.
#pragma once
typedef struct {
    Object base;
    u32 type;
    union {
        void *string;
        u8 data[16];
    };
} Box;
typedef struct { float x, y; } Pair;
typedef struct { float x, y, w, h; } Bounds;
enum { BOX_STRING = 12, WRONG_TYPE = 0x80028ca0 };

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
