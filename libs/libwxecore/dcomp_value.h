// SPDX-License-Identifier: MIT
// Property objects of DirectComposition: transforms, the rectangle clip and
// the effect group. One object can serve many visuals. A commit evaluates it,
// so later changes stay invisible until the next one. Included in dcomp.h.
#pragma once
extern double sin(double), cos(double), tan(double);

static const Guid dc_effect_id = {0xec81b08f,0xbfcb,0x4e8d,{0xb1,0x93,0xa9,0x15,0x58,0x79,0x99,0xe8}};
static const Guid dc_transform3_id = {0x71185722,0x246b,0x41f2,{0xaa,0xd1,0x04,0x43,0xf7,0xf4,0xbf,0xc2}};
static const Guid dc_transform_id = {0xfd55faa7,0x37e0,0x4c20,{0x95,0xd2,0x9b,0xe4,0x5b,0xc3,0x3f,0x55}};
static const Guid dc_clip_id = {0x64ac3703,0x9d3f,0x45ec,{0xa1,0x09,0x7c,0xac,0x0e,0x7a,0x13,0xa7}};
typedef enum { VALUE_TRANSLATE, VALUE_SCALE, VALUE_ROTATE, VALUE_SKEW, VALUE_MATRIX, VALUE_GROUP,
               VALUE_CLIP, VALUE_EFFECT, VALUE_KINDS } ValueKind;
static const Guid dc_value_ids[VALUE_KINDS] = {
    {0x06791122,0xc6f0,0x417d,{0x83,0x23,0x26,0x9e,0x98,0x7f,0x59,0x54}},
    {0x71fde914,0x40ef,0x45ef,{0xbd,0x51,0x68,0xb0,0x37,0xc3,0x39,0xf9}},
    {0x641ed83c,0xae96,0x46c5,{0x90,0xdc,0x32,0x77,0x4c,0xc5,0xc6,0xd5}},
    {0xe57aa735,0xdcdb,0x4c72,{0x9c,0x61,0x05,0x91,0xf5,0x88,0x89,0xee}},
    {0x16cdff07,0xc503,0x419c,{0x83,0xf2,0x09,0x65,0xc7,0xaf,0x1f,0xa6}},
    {0xfd55faa7,0x37e0,0x4c20,{0x95,0xd2,0x9b,0xe4,0x5b,0xc3,0x3f,0x55}}, // a group is a plain transform
    {0x9842ad7d,0xd9cf,0x4908,{0xae,0xd7,0x48,0xb5,0x1d,0xa5,0xe7,0xc2}},
    {0xa7929a74,0xe6b2,0x4bd6,{0x8b,0x95,0x40,0x40,0x11,0x9c,0xa3,0x4d}},
};
typedef struct Value Value;
struct Value {
    Object base;
    ValueKind kind;
    unsigned count;
    float f[12];    // in the order of the setters
    Value *inner;   // transform of an effect group
    Value *parts[]; // members of a transform group
};
static const void *const value_methods[VALUE_KINDS][27];
static int value_is(const Object *o, ValueKind first, ValueKind last) {
    for (ValueKind k = first; o && k <= last; ++k)
        if (o->methods == value_methods[k]) return 1;
    return 0;
}
static Hr value_query(Value *v, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    int transform = v->kind <= VALUE_GROUP;
    if (!matches(iid, &unknown) && !matches(iid, &dc_value_ids[v->kind]) &&
        !(v->kind == VALUE_CLIP && matches(iid, &dc_clip_id)) &&
        !(v->kind != VALUE_CLIP && matches(iid, &dc_effect_id)) &&
        !(transform && (matches(iid, &dc_transform_id) || matches(iid, &dc_transform3_id)))) return NO_INTERFACE;
    retain(&v->base);
    *out = v;
    return 0;
}
static unsigned value_release(Value *v) {
    unsigned n = __atomic_sub_fetch(&v->base.refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    for (unsigned i = 0; i < v->count; ++i) value_release(v->parts[i]);
    if (v->inner) value_release(v->inner);
    HeapFree(GetProcessHeap(), 0, v);
    return 0;
}
static void swap_lock(void);
static void swap_unlock(void);
static Hr value_put(Value *v, unsigned at, float x) {
    swap_lock();
    v->f[at] = x;
    swap_unlock();
    return 0;
}
#define VALUE_SETTER(i) static Hr value_set##i(Value *v, float x) { return value_put(v, i, x); }
VALUE_SETTER(0) VALUE_SETTER(1) VALUE_SETTER(2) VALUE_SETTER(3) VALUE_SETTER(4) VALUE_SETTER(5)
VALUE_SETTER(6) VALUE_SETTER(7) VALUE_SETTER(8) VALUE_SETTER(9) VALUE_SETTER(10) VALUE_SETTER(11)
static Hr value_matrix_set(Value *v, const Matrix32 *m) {
    if (!m) return DC_INVALID;
    swap_lock();
    __builtin_memcpy(v->f, m, sizeof *m);
    swap_unlock();
    return 0;
}
static Hr value_element(Value *v, int row, int column, float x) {
    return row < 0 || row > 2 || column < 0 || column > 1 ? DC_INVALID : value_put(v, row * 2 + column, x);
}
static Hr value_inner(Value *v, Object *transform) {
    if (transform && !value_is(transform, VALUE_TRANSLATE, VALUE_GROUP)) return DC_INVALID;
    if (transform) retain(transform);
    swap_lock();
    Value *old = v->inner;
    v->inner = (Value *)transform;
    swap_unlock();
    if (old) value_release(old);
    return 0;
}
// The animation variant of each overloaded setter comes first and fails:
// there is no composition clock that could run an animation.
#define VALUE_HEAD value_query, retain, value_release
#define VALUE_PAIR(i) d3d_unsupported, value_set##i
static const void *const value_methods[VALUE_KINDS][27] = {
    [VALUE_TRANSLATE] = {VALUE_HEAD, VALUE_PAIR(0), VALUE_PAIR(1)},
    [VALUE_SCALE] = {VALUE_HEAD, VALUE_PAIR(0), VALUE_PAIR(1), VALUE_PAIR(2), VALUE_PAIR(3)},
    [VALUE_ROTATE] = {VALUE_HEAD, VALUE_PAIR(0), VALUE_PAIR(1), VALUE_PAIR(2)},
    [VALUE_SKEW] = {VALUE_HEAD, VALUE_PAIR(0), VALUE_PAIR(1), VALUE_PAIR(2), VALUE_PAIR(3)},
    [VALUE_MATRIX] = {VALUE_HEAD, value_matrix_set, d3d_unsupported, value_element},
    [VALUE_GROUP] = {VALUE_HEAD},
    [VALUE_CLIP] = {VALUE_HEAD, VALUE_PAIR(0), VALUE_PAIR(1), VALUE_PAIR(2), VALUE_PAIR(3), VALUE_PAIR(4),
                    VALUE_PAIR(5), VALUE_PAIR(6), VALUE_PAIR(7), VALUE_PAIR(8), VALUE_PAIR(9), VALUE_PAIR(10),
                    VALUE_PAIR(11)},
    [VALUE_EFFECT] = {VALUE_HEAD, VALUE_PAIR(0), value_inner},
};
static Matrix32 value_matrix(const Value *v) {
    const float *f = v->f;
    const double degree = 3.14159265358979323846 / 180;
    Matrix32 m = identity;
    switch (v->kind) {
        case VALUE_TRANSLATE:
            m.m[4] = f[0];
            m.m[5] = f[1];
            break;
        case VALUE_SCALE:
            m = (Matrix32){{f[0], 0, 0, f[1], f[2] - f[0] * f[2], f[3] - f[1] * f[3]}};
            break;
        case VALUE_ROTATE: {
            float s = sin(f[0] * degree), c = cos(f[0] * degree);
            m = (Matrix32){{c, s, -s, c, f[1] - f[1] * c + f[2] * s, f[2] - f[1] * s - f[2] * c}};
            break;
        }
        case VALUE_SKEW: {
            float x = tan(f[0] * degree), y = tan(f[1] * degree);
            m = (Matrix32){{1, y, x, 1, -f[3] * x, -f[2] * y}};
            break;
        }
        case VALUE_MATRIX: __builtin_memcpy(&m, f, sizeof m); break;
        case VALUE_GROUP:
            for (unsigned i = 0; i < v->count; ++i) {
                Matrix32 part = value_matrix(v->parts[i]);
                m = multiply(&m, &part);
            }
            break;
        case VALUE_EFFECT: if (v->inner) m = value_matrix(v->inner); break;
        default: break;
    }
    return m;
}
static Hr value_new(ValueKind kind, Object *const *parts, unsigned count, void **out) {
    if (!out) return DC_INVALID;
    *out = NULL;
    if (count && !parts) return DC_INVALID;
    for (unsigned i = 0; i < count; ++i)
        if (!value_is(parts[i], VALUE_TRANSLATE, VALUE_GROUP)) return DC_INVALID;
    if (count > 4096) return DC_INVALID;
    Value *v = HeapAlloc(GetProcessHeap(), 8, sizeof(*v) + count * sizeof(*v->parts));
    if (!v) return NO_MEMORY;
    v->base = (Object){value_methods[kind], 1};
    v->kind = kind;
    v->count = count;
    for (unsigned i = 0; i < count; ++i) {
        retain(parts[i]);
        v->parts[i] = (Value *)parts[i];
    }
    if (kind == VALUE_MATRIX) __builtin_memcpy(v->f, &identity, sizeof identity);
    if (kind == VALUE_SCALE) v->f[0] = v->f[1] = 1;
    if (kind == VALUE_EFFECT) v->f[0] = 1;
    *out = v;
    return 0;
}
#define VALUE_MAKER(name, kind) \
    static Hr comp_##name(Object *o, void **out) { (void)o; return value_new(kind, NULL, 0, out); }
VALUE_MAKER(translate, VALUE_TRANSLATE)
VALUE_MAKER(scale, VALUE_SCALE)
VALUE_MAKER(rotate, VALUE_ROTATE)
VALUE_MAKER(skew, VALUE_SKEW)
VALUE_MAKER(matrix, VALUE_MATRIX)
VALUE_MAKER(clip, VALUE_CLIP)
VALUE_MAKER(effect, VALUE_EFFECT)
static Hr comp_group(Object *o, Object *const *parts, unsigned count, void **out) {
    (void)o;
    return value_new(VALUE_GROUP, parts, count, out);
}
