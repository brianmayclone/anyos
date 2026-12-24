// SPDX-License-Identifier: MIT
// Property objects of DirectComposition: transforms, the rectangle clip and
// the effect group. One object can serve many visuals. A commit evaluates it,
// so later changes stay invisible until the next one.
#pragma once
#include "../d3d11/object.h"
#include "matrix.h"

typedef enum { VALUE_TRANSLATE, VALUE_SCALE, VALUE_ROTATE, VALUE_SKEW, VALUE_MATRIX, VALUE_GROUP,
               VALUE_CLIP, VALUE_EFFECT, VALUE_KINDS } ValueKind;
typedef struct Value Value;
struct Value {
    Object base;
    ValueKind kind;
    unsigned count;
    float f[12];    // in the order of the setters
    Value *inner;   // transform of an effect group
    Value *parts[]; // members of a transform group
};

int value_is(const Object *o, ValueKind first, ValueKind last);
unsigned value_release(Value *v);
Matrix32 value_matrix(const Value *v);
Hr comp_group(Object *o, Object *const *parts, unsigned count, void **out);
Hr comp_translate(Object *o, void **out);
Hr comp_scale(Object *o, void **out);
Hr comp_rotate(Object *o, void **out);
Hr comp_skew(Object *o, void **out);
Hr comp_matrix(Object *o, void **out);
Hr comp_clip(Object *o, void **out);
Hr comp_effect(Object *o, void **out);
