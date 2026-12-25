// SPDX-License-Identifier: MIT
// Win64 ID2D1Properties, ID2D1Effect and their separately queryable image.
// All built-in parameters use the published D2D property order and types.
#pragma once

static const Guid properties_id = {0x483473d7,0xcd46,0x4f9d,{0x9d,0x3a,0x31,0x12,0xaa,0x80,0x15,0x9d}};
static const Guid effect_id = {0x28211a43,0x7d89,0x476f,{0x81,0x81,0x2d,0x61,0x59,0xb2,0x20,0xad}};
enum { FX_TRANSFORM, FX_ATLAS, FX_MATRIX, FX_FLOOD, FX_SCALE, FX_TILE, FX_AFFINE, FX_BLUR, FX_SHADOW, FX_BUILTINS };
typedef union { unsigned integer; float v[20]; uint8_t bytes[80]; } FxValue;
typedef struct { XmlSlice name; unsigned type; FxValue value; } FxDefault;
typedef struct {
    Guid id;
    XmlSlice name;
    unsigned inputs, count;
    FxDefault defaults[5];
} FxClass;
#define FX_STR(x) {L##x, sizeof(L##x)/2 - 1}
#define FX_IDENTITY { .v = {1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1} }
#define FX_INFINITE { .v = {0,0,__builtin_inff(),__builtin_inff()} }
#define FX_UNLIMITED { .v = {-__FLT_MAX__,-__FLT_MAX__,__FLT_MAX__,__FLT_MAX__} }
static const FxClass builtin[FX_BUILTINS] = {
    [FX_TRANSFORM] = {
        {0xe8467b04,0xec61,0x4b8a,{0xb5,0xde,0xd4,0xd7,0x3d,0xeb,0xea,0x5a}},
        FX_STR("3D Transform"), 1, 3, {
            {FX_STR("InterpolationMode"),11,{1}}, {FX_STR("BorderMode"),11,{0}},
            {FX_STR("TransformMatrix"),16,FX_IDENTITY}
        }
    },
    [FX_ATLAS] = {
        {0x913e2be4,0xfdcf,0x4fe2,{0xa5,0xf0,0x24,0x54,0xf1,0x4f,0xf4,8}},
        FX_STR("Atlas"), 1, 2, {
            {FX_STR("InputRect"),8,FX_UNLIMITED}, {FX_STR("InputPaddingRect"),8,FX_UNLIMITED}
        }
    },
    [FX_MATRIX] = {
        {0x921f03d6,0x641c,0x47df,{0x85,0x2d,0xb4,0xbb,0x61,0x53,0xae,0x11}},
        FX_STR("Color Matrix"), 1, 3, {
            {FX_STR("ColorMatrix"),17,FX_IDENTITY}, {FX_STR("AlphaMode"),11,{1}},
            {FX_STR("ClampOutput"),2,{0}}
        }
    },
    [FX_FLOOD] = {
        {0x61c23c20,0xae69,0x4d8e,{0x94,0xcf,0x50,7,0x8d,0xf6,0x38,0xf2}},
        FX_STR("Flood"), 0, 1, {{FX_STR("Color"),8,{.v={0,0,0,1}}}}
    },
    [FX_SCALE] = {
        {0x9daf9369,0x3846,0x4d0e,{0xa4,0x4e,12,0x60,0x79,0x34,0xa5,0xd7}},
        FX_STR("Scale"), 1, 5, {
            {FX_STR("Scale"),6,{.v={1,1}}}, {FX_STR("CenterPoint"),6,{0}},
            {FX_STR("InterpolationMode"),11,{1}}, {FX_STR("BorderMode"),11,{0}},
            {FX_STR("Sharpness"),5,{0}}
        }
    },
    [FX_TILE] = {
        {0xb0784138,0x3b76,0x4bc5,{0xb1,0x3b,15,0xa2,0xad,2,0x65,0x9f}},
        FX_STR("Tile"), 1, 1, {{FX_STR("Rect"),8,FX_INFINITE}}
    },
    [FX_AFFINE] = {
        {0x6aa97485,0x6354,0x4cfc,{0x90,0x8c,0xe4,0xa7,0x4f,0x62,0xc9,0x6c}},
        FX_STR("2D Affine Transform"), 1, 4, {
            {FX_STR("InterpolationMode"),11,{1}}, {FX_STR("BorderMode"),11,{0}},
            {FX_STR("TransformMatrix"),14,{.v={1,0,0,1}}}, {FX_STR("Sharpness"),5,{0}}
        }
    },
    [FX_BLUR] = {
        {0x1feb6d69,0x2fe6,0x4ac9,{0x8c,0x58,0x1d,0x7f,0x93,0xe7,0xa6,0xa5}},
        FX_STR("Gaussian Blur"), 1, 3, {
            {FX_STR("StandardDeviation"),5,{.v={3}}}, {FX_STR("Optimization"),11,{1}},
            {FX_STR("BorderMode"),11,{0}}
        }
    },
    [FX_SHADOW] = {
        {0xc67ea361,0x1863,0x4e69,{0x89,0xdb,0x69,0x5d,0x3e,0x9a,0x5b,0x6b}},
        FX_STR("Shadow"), 1, 3, {
            {FX_STR("BlurStandardDeviation"),5,{.v={3}}}, {FX_STR("Color"),8,{.v={0,0,0,1}}},
            {FX_STR("Optimization"),11,{1}}
        }
    }
};
#undef FX_INFINITE
#undef FX_UNLIMITED
#undef FX_IDENTITY
static const XmlSlice system_names[] = {
    FX_STR("CLSID"), FX_STR("DisplayName"), FX_STR("Author"), FX_STR("Category"),
    FX_STR("Description"), FX_STR("Inputs"), FX_STR("Cached"), FX_STR("Precision"),
    FX_STR("MinInputs"), FX_STR("MaxInputs")
};
#undef FX_STR
static const FxClass *builtin_class(const Guid *id) {
    for (unsigned i = 0; i < FX_BUILTINS; i++)
        if (same(&builtin[i].id, id)) return &builtin[i];
    return NULL;
}
static int is_builtin(const Guid *id) { return builtin_class(id) != NULL; }
static Hr effects(Factory *f, Guid *items, unsigned count, unsigned *n, unsigned *total) {
    if (count && !items) return BAD_ARG;
    LOCK(f);
    unsigned found = 0;
    for (unsigned i = 0; i < FX_BUILTINS; i++) {
        if (found < count) items[found] = builtin[i].id;
        ++found;
    }
    for (Registration *r = f->registry; r; r = r->next) {
        if (found < count) items[found] = r->id;
        ++found;
    }
    if (n) *n = found > count ? count : found;
    if (total) *total = found;
    return found > count ? FX_BUFFER : 0;
}
static const void *const fx_methods[19], *const output_methods[4];
typedef struct Graph Graph;
static unsigned author_release(Object *o);
typedef struct {
    Object base;
    Surface output;
    const FxClass *type;
    Registration *reg;
    Device *device;
    Surface *impl;
    Graph *graph;
    Surface *inputs[FX_MAX_INPUTS];
    unsigned count, input_count, cached, precision, changed;
    FxValue values[];
} Effect;

static Hr fx_query(Effect *e, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid || !(same(iid,&unknown) || same(iid,&properties_id) ||
                  (e->device && same(iid,&effect_id)))) return NO_INTERFACE;
    *out = e;
    retain(&e->base);
    return 0;
}
static unsigned fx_release(Effect *e) {
    unsigned n = __atomic_sub_fetch(&e->base.refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    for (unsigned i = 0; i < e->input_count; i++)
        if (e->inputs[i]) SURFACE_FN(e->inputs[i],2)(e->inputs[i]);
    if (e->graph) author_release((Object *)e->graph);
    if (e->impl) SURFACE_FN(e->impl,2)(e->impl);
    if (e->reg) drop_registration(e->reg);
    if (e->device) release(&e->device->base);
    release(&e->base.owner->base);
    HeapFree(GetProcessHeap(), 0, e);
    return 0;
}
static Effect *image_effect(Surface *s) {
    return (Effect *)((uint8_t *)s - offsetof(Effect,output));
}
static unsigned output_add(Surface *s) { return retain(&image_effect(s)->base); }
static unsigned output_drop(Surface *s) { return fx_release(image_effect(s)); }
static void output_factory(Surface *s, Factory **out) { get_factory(&image_effect(s)->base,out); }
static Hr output_query(Surface *s, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid || !(same(iid,&unknown) || same(iid,&resource) || same(iid,&image_id)))
        return NO_INTERFACE;
    *out = s;
    output_add(s);
    return 0;
}
static const void *const output_methods[] = {output_query, output_add, output_drop, output_factory};

enum { FX_SYSTEM = 0x80000000u };
static unsigned fx_count(Effect *e) { return e->count; }
static XmlSlice fx_name(Effect *e, unsigned i) {
    if (i - FX_SYSTEM < 10) return system_names[i - FX_SYSTEM];
    if (i >= e->count) return (XmlSlice){0};
    return e->reg ? e->reg->property[i].name : e->type->defaults[i].name;
}
static unsigned fx_length(Effect *e, unsigned i) { return fx_name(e,i).len; }
static Hr fx_copy_name(Effect *e, unsigned i, uint16_t *out, unsigned size) {
    XmlSlice s = fx_name(e,i);
    if (!s.p) return FX_INVALID_PROPERTY;
    if (!out || size <= s.len) return FX_BUFFER;
    for (unsigned j = 0; j < s.len; ++j) out[j] = s.p[j];
    out[s.len] = 0;
    return 0;
}
static unsigned fx_index(Effect *e, const uint16_t *name) {
    for (unsigned i = 0; i < e->count; ++i)
        if (slice_is(fx_name(e,i),name)) return i;
    for (unsigned i = 0; i < 10; ++i)
        if (slice_is(system_names[i],name)) return FX_SYSTEM + i;
    return UINT32_MAX;
}
static unsigned fx_type(Effect *e, unsigned i) {
    static const unsigned sys[] = {13,1,1,1,1,12,2,11,3,3};
    if (i - FX_SYSTEM < 10) return sys[i - FX_SYSTEM];
    if (i >= e->count) return 0;
    return e->reg ? e->reg->property[i].type : e->type->defaults[i].type;
}
static XmlSlice fx_string(Effect *e, unsigned i) {
    if (i < e->count && e->reg) return e->reg->property[i].value;
    if (i - FX_SYSTEM - 1 < 4) {
        if (e->reg) return e->reg->metadata[i - FX_SYSTEM - 1];
        if (i == FX_SYSTEM + 1) return e->type->name;
    }
    return (XmlSlice){0};
}
static unsigned fx_size(Effect *e, unsigned i) {
    static const unsigned sizes[] = {0,0,4,4,4,4,8,12,16,0,8,4,4,16,24,48,64,80,8};
    unsigned type = fx_type(e,i);
    return type == 1 ? (fx_string(e,i).len+1)*2 : sizes[type];
}
static Hr fx_set(Effect *e, unsigned i, unsigned type, const uint8_t *data, unsigned size) {
    unsigned actual = fx_type(e,i);
    if (!actual) return FX_INVALID_PROPERTY;
    if (!data || !size || size != fx_size(e,i) || (type && type != actual)) return BAD_ARG;
    if (i < e->count && e->reg) {
        PropertySetter set = e->reg->property[i].set;
        if (!set || !e->impl) return UNSUPPORTED;
        Hr hr = set(e->impl,data,size);
        if (!hr) __atomic_store_n(&e->changed,1,__ATOMIC_RELEASE);
        return hr;
    }
    LOCK(e->base.owner);
    if (i == FX_SYSTEM + 6) __builtin_memcpy(&e->cached,data,4);
    else if (i == FX_SYSTEM + 7) __builtin_memcpy(&e->precision,data,4);
    else if (i < e->count) {
        for (unsigned j = 0; j < size; ++j) e->values[i].bytes[j] = data[j];
    } else return FX_INVALID_PROPERTY;
    return 0;
}
static Hr fx_get(Effect *e, unsigned i, unsigned type, uint8_t *data, unsigned size) {
    unsigned actual = fx_type(e,i), length = fx_size(e,i);
    if (!actual) return FX_INVALID_PROPERTY;
    if (!data || (type && type != actual)) return BAD_ARG;
    if (size < length) return FX_BUFFER;
    if (i < e->count && e->impl && e->reg->property[i].get)
        return e->reg->property[i].get(e->impl,data,size,NULL);
    LOCK(e->base.owner);
    if (actual == 1) {
        XmlSlice s = fx_string(e,i);
        for (unsigned j = 0; j < s.len; ++j) __builtin_memcpy(data+2*j,s.p+j,2);
        data[length-2] = data[length-1] = 0;
        return 0;
    }
    if (!length || length > sizeof(FxValue) || actual == 10 || actual == 18) return UNSUPPORTED;
    const void *src;
    if (i < e->count) src = e->values[i].bytes;
    else if (i == FX_SYSTEM) src = e->reg ? &e->reg->id : &e->type->id;
    else if (i == FX_SYSTEM+6) src = &e->cached;
    else if (i == FX_SYSTEM+7) src = &e->precision;
    else src = &e->input_count;
    for (unsigned j = 0; j < length; ++j) data[j] = ((const uint8_t *)src)[j];
    return 0;
}
static Hr fx_set_named(Effect *e, const uint16_t *name, unsigned type, const uint8_t *data, unsigned size) {
    return fx_set(e,fx_index(e,name),type,data,size);
}
static Hr fx_get_named(Effect *e, const uint16_t *name, unsigned type, uint8_t *data, unsigned size) {
    return fx_get(e,fx_index(e,name),type,data,size);
}
static void fx_input(Effect *e, unsigned i, Surface *input, int invalidate) {
    (void)invalidate;
    if (i >= e->input_count || input == &e->output) return;
    if (input) SURFACE_FN(input,1)(input);
    Surface *old;
    {
        LOCK(e->base.owner);
        old = e->inputs[i];
        e->inputs[i] = input;
    }
    if (old) SURFACE_FN(old,2)(old);
}
static Hr fx_set_count(Effect *e, unsigned n) { return n == e->input_count ? 0 : BAD_ARG; }
static void fx_get_input(Effect *e, unsigned i, Surface **out) {
    if (!out) return;
    LOCK(e->base.owner);
    *out = i < e->input_count ? e->inputs[i] : NULL;
    if (*out) SURFACE_FN(*out,1)(*out);
}
static unsigned fx_inputs(Effect *e) { return e->input_count; }
static void fx_output(Effect *e, Surface **out) {
    if (out) { *out = &e->output; retain(&e->base); }
}
static const void *const fx_methods[] = {
    fx_query, retain, fx_release, fx_count, fx_copy_name, fx_length, fx_type, fx_index,
    fx_set_named, fx_set, fx_get_named, fx_get, fx_size, MISSING(no_subproperties, absent1),
    fx_input, fx_set_count, fx_get_input, fx_inputs, fx_output
};

static Registration *find_registration(Factory *f, const Guid *id) {
    LOCK(f);
    for (Registration *r = f->registry; r; r = r->next)
        if (same(&r->id,id)) {
            __atomic_add_fetch(&r->refs,1,__ATOMIC_RELAXED);
            return r;
        }
    return NULL;
}
static Hr make_effect(Factory *f, Device *device, Point dpi, const Guid *id, Effect **out);
#include "d2d_author.h"
static Hr make_effect(Factory *f, Device *device, Point dpi, const Guid *id, Effect **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!id) return BAD_ARG;
    const FxClass *type = builtin_class(id);
    Registration *r = type ? NULL : find_registration(f,id);
    if (!type && !r) { GFX_COUNT(GS_EFFECT_MISSING); return FX_NOT_REGISTERED; }
    unsigned count = type ? type->count : r->count;
    Effect *e = create(f,fx_methods,sizeof *e + count * sizeof(FxValue));
    if (!e) { if (r) drop_registration(r); return NO_MEMORY; }
    e->type = type;
    e->reg = r;
    e->device = device;
    e->count = count;
    e->input_count = type ? type->inputs : r->inputs;
    e->output.methods = output_methods;
    if (device) retain(&device->base);
    if (type) {
        for (unsigned i = 0; i < count; ++i)
            for (unsigned j = 0; j < sizeof(FxValue); ++j)
                e->values[i].bytes[j] = type->defaults[i].value.bytes[j];
    } else if (device) {
        Hr hr = initialize_effect(e,dpi);
        if (hr) { GFX_COUNT(GS_EFFECT_INIT_FAILED); fx_release(e); return hr; }
        e->changed = 1;
    }
    *out = e;
    return 0;
}
static Hr effect_properties(Factory *f, const Guid *id, Effect **out) {
    return make_effect(f,NULL,(Point){96,96},id,out);
}
static Hr create_effect(Target *t, const Guid *id, Effect **out) {
    return make_effect(t->base.owner,t->device,t->dpi,id,out);
}
