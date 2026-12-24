// SPDX-License-Identifier: MIT
// Visuals of a tree. Methods change the pending state, a commit copies it.
#include "visual.h"
#include "scene.h"
#include "surface.h"
#include "../d3d11/provider.h"

static const Guid dc_visual_id = {0x4d93059d,0x097b,0x4651,{0x9a,0x60,0xf0,0xf2,0x51,0x16,0xe2,0xf3}};
static const Guid dc_visual2_id = {0xe8de1639,0x4331,0x4b26,{0xbc,0x5f,0x6a,0x32,0x1d,0x34,0x7a,0x85}};
static const Guid dc_visual_debug_id = {0xfed2b808,0x5eb4,0x43a0,{0xae,0xa3,0x35,0xf6,0x52,0x80,0xf9,0x1b}};
static const Guid dc_visual3_id = {0x2775f462,0xb6c1,0x4015,{0xb0,0xbe,0xb3,0xe7,0xd6,0xa4,0x97,0x6d}};

void visual_drop_state(VisualState *s) {
    real_release(s->content);
    if (s->transform) value_release(s->transform);
    if (s->clipper) value_release(s->clipper);
    if (s->effect) value_release(s->effect);
    for (unsigned i = 0; i < s->count; ++i) visual_release(s->children[i]);
    if (s->children) HeapFree(GetProcessHeap(), 0, s->children);
    *s = (VisualState){0};
}
unsigned visual_release(Visual *v) {
    unsigned n = __atomic_sub_fetch(&v->base.refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    comp_lock();
    for (Visual **p = &v->device->visuals; *p; p = &(*p)->next)
        if (*p == v) {
            *p = v->next;
            break;
        }
    for (unsigned i = 0; i < v->pending.count; ++i) v->pending.children[i]->parent = NULL;
    comp_unlock();
    visual_drop_state(&v->pending);
    visual_drop_state(&v->live);
    comp_release(v->device);
    HeapFree(GetProcessHeap(), 0, v);
    return 0;
}
static Hr visual_query(Object *o, const Guid *iid, void **out) {
    if (iid && (guid_equal(iid, &dc_visual2_id) || guid_equal(iid, &dc_visual_debug_id) || guid_equal(iid, &dc_visual3_id)))
        iid = &dc_visual_id; // each extends the previous one
    return simple_query(o, iid, &dc_visual_id, out);
}

static Hr visual_offset_x(Visual *v, float x) {
    comp_lock();
    v->pending.x = x;
    v->changed = 1;
    comp_unlock();
    return 0;
}
static Hr visual_offset_y(Visual *v, float y) {
    comp_lock();
    v->pending.y = y;
    v->changed = 1;
    comp_unlock();
    return 0;
}
static Hr visual_object(Visual *v, Value **slot, Object *object, ValueKind first, ValueKind last) {
    if (object && !value_is(object, first, last)) return DC_INVALID;
    if (object) com_retain(object);
    comp_lock();
    Value *old = *slot;
    *slot = (Value *)object;
    v->changed = 1;
    comp_unlock();
    if (old) value_release(old);
    return 0;
}
static Hr visual_matrix(Visual *v, const Matrix32 *m) {
    if (!m) return DC_INVALID;
    comp_lock();
    v->pending.matrix = *m;
    comp_unlock();
    return visual_object(v, &v->pending.transform, NULL, 0, 0);
}
static Hr visual_transform(Visual *v, Object *object) {
    return object ? visual_object(v, &v->pending.transform, object, VALUE_TRANSLATE, VALUE_GROUP)
                  : visual_matrix(v, &matrix_identity);
}
// Drawing is flat. Depth has no effect without perspective, so an affine
// matrix keeps its x and y part.
static Hr visual_matrix4(Visual *v, const float (*m)[4]) {
    if (!m) return DC_INVALID;
    if (m[0][3] || m[1][3] || m[3][3] != 1) return UNSUPPORTED;
    Matrix32 flat = {{m[0][0], m[0][1], m[1][0], m[1][1], m[3][0], m[3][1]}};
    return visual_matrix(v, &flat);
}
static Hr visual_effect(Visual *v, Object *object) {
    return value_is(object, VALUE_TRANSLATE, VALUE_GROUP)
               ? visual_object(v, &v->pending.effect, object, VALUE_TRANSLATE, VALUE_GROUP)
               : visual_object(v, &v->pending.effect, object, VALUE_EFFECT, VALUE_EFFECT);
}
static Hr visual_opacity(Visual *v, float x) {
    comp_lock();
    v->pending.opacity = x;
    v->changed = 1;
    comp_unlock();
    return 0;
}
static Hr visual_visible(Visual *v, int on) {
    comp_lock();
    v->pending.hidden = !on;
    v->changed = 1;
    comp_unlock();
    return 0;
}
static Hr visual_depth(Visual *v, float z) { (void)v; (void)z; return 0; }
static Hr visual_debug(Visual *v) { (void)v; return 0; }
static Hr visual_no_object(Visual *v, void *object) { (void)v; return object ? DC_INVALID : 0; }
static Hr visual_mode(Visual *v, unsigned mode) { (void)v; return mode == UINT32_MAX || mode < 2 ? 0 : DC_INVALID; }
static Hr visual_clip(Visual *v, const float *rect) {
    if (!rect) return DC_INVALID;
    comp_lock();
    v->pending.clipped = 1;
    __builtin_memset(v->pending.clip, 0, sizeof v->pending.clip);
    __builtin_memcpy(v->pending.clip, rect, 4 * sizeof *rect);
    comp_unlock();
    return visual_object(v, &v->pending.clipper, NULL, 0, 0);
}
static Hr visual_clip_object(Visual *v, Object *object) {
    Hr hr = visual_object(v, &v->pending.clipper, object, VALUE_CLIP, VALUE_CLIP);
    if (!hr) v->pending.clipped = 0;
    return hr;
}
static Hr visual_content(Visual *v, Object *content) {
    if (content) {
        // Accept composition chains and surfaces of this library.
        if (content->methods != pane_methods &&
            (content->methods != swap_methods || ((Swap *)content)->desc.window)) return DC_INVALID;
        com_retain(content);
    }
    comp_lock();
    Object *old = v->pending.content;
    v->pending.content = content;
    v->changed = 1;
    comp_unlock();
    real_release(old);
    return 0;
}
static Hr visual_add(Visual *v, Visual *child, int above, Visual *beside) {
    if (!child || child->base.methods != visual_methods || child->device != v->device) return DC_INVALID;
    comp_lock();
    Hr hr = child->parent || child->rooted ? DC_INVALID : 0;
    for (Visual *p = v; p && !hr; p = p->parent) if (p == child) hr = DC_INVALID;
    VisualState *s = &v->pending;
    // Without a sibling, TRUE inserts below all children and FALSE above.
    unsigned at = above ? 0 : s->count;
    if (beside && !hr) {
        for (at = 0; at < s->count && s->children[at] != beside; ++at) {}
        if (at == s->count) hr = DC_INVALID;
        else if (above) ++at;
    }
    if (!hr) {
        Visual **list = HeapAlloc(GetProcessHeap(), 0, (s->count + 1) * sizeof(*list));
        if (!list) hr = NO_MEMORY;
        else {
            for (unsigned i = 0; i < s->count; ++i) list[i + (i >= at)] = s->children[i];
            list[at] = child;
            com_retain(&child->base);
            child->parent = v;
            if (s->children) HeapFree(GetProcessHeap(), 0, s->children);
            s->children = list;
            ++s->count;
            v->changed = 1;
        }
    }
    comp_unlock();
    return hr;
}
static Hr visual_remove(Visual *v, Visual *child) {
    comp_lock();
    VisualState *s = &v->pending;
    unsigned at = 0;
    while (at < s->count && s->children[at] != child) ++at;
    int found = at < s->count;
    if (found) {
        for (--s->count; at < s->count; ++at) s->children[at] = s->children[at + 1];
        child->parent = NULL;
        v->changed = 1;
    }
    comp_unlock();
    if (found) visual_release(child);
    return found ? 0 : DC_INVALID;
}
static Hr visual_remove_all(Visual *v) {
    comp_lock();
    Visual **list = v->pending.children;
    unsigned count = v->pending.count;
    v->pending.children = NULL;
    v->pending.count = 0;
    for (unsigned i = 0; i < count; ++i) list[i]->parent = NULL;
    v->changed = 1;
    comp_unlock();
    for (unsigned i = 0; i < count; ++i) visual_release(list[i]);
    if (list) HeapFree(GetProcessHeap(), 0, list);
    return 0;
}
static Hr visual_composite(Visual *v, unsigned mode) {
    (void)v;
    return mode == UINT32_MAX || !mode ? 0 : com_unsupported(NULL); // source over
}
// Overloads follow the reversed order of the Microsoft C++ vtable: the
// animation, transform object and clip object variants come first.
const void *const visual_methods[34] = {
    visual_query, com_retain, visual_release, com_unsupported, visual_offset_x, com_unsupported,
    visual_offset_y, visual_transform, visual_matrix, visual_no_object, visual_effect,
    visual_mode, visual_mode, visual_clip_object, visual_clip, visual_content, visual_add,
    visual_remove, visual_remove_all, visual_composite,
    visual_mode, visual_mode, // opacity mode, back face
    visual_debug, visual_debug, visual_debug, visual_debug,
    visual_mode, com_unsupported, visual_depth, com_unsupported, visual_opacity,
    com_unsupported, visual_matrix4, visual_visible
};

Hr comp_visual(Object *o, void **out) {
    CompDevice *d = comp_of(o);
    if (!out) return DC_INVALID;
    *out = NULL;
    Visual *v = HeapAlloc(GetProcessHeap(), 8, sizeof(*v));
    if (!v) return NO_MEMORY;
    v->base = (Object){visual_methods, 1};
    v->device = d;
    v->pending.matrix = v->live.matrix = matrix_identity;
    v->pending.opacity = v->live.opacity = 1;
    com_retain(&d->base);
    comp_lock();
    v->next = d->visuals;
    d->visuals = v;
    comp_unlock();
    *out = v;
    return 0;
}
// Replace the live state. The previous one leaves through *old, because its
// references may only be dropped outside the lock.
int commit_visual(Visual *v, VisualState *old) {
    VisualState next = v->pending;
    if (next.count) {
        next.children = HeapAlloc(GetProcessHeap(), 0, next.count * sizeof(*next.children));
        if (!next.children) return 0;
        for (unsigned i = 0; i < next.count; ++i) {
            next.children[i] = v->pending.children[i];
            com_retain(&next.children[i]->base);
        }
    } else next.children = NULL;
    if (next.content) com_retain(next.content);
    if (next.transform) next.matrix = value_matrix(next.transform);
    if (next.clipper) {
        next.clipped = 1;
        __builtin_memcpy(next.clip, next.clipper->f, sizeof next.clip);
    }
    if (next.effect) {
        Matrix32 m = value_matrix(next.effect);
        next.matrix = matrix_multiply(&next.matrix, &m);
        if (next.effect->kind == VALUE_EFFECT) next.opacity *= next.effect->f[0];
    }
    next.transform = next.clipper = next.effect = NULL;
    *old = v->live;
    v->live = next;
    v->changed = 0;
    return 1;
}
// A property object may have changed without its visuals knowing.
int visual_due(const Visual *v) {
    return v->changed || v->pending.transform || v->pending.clipper || v->pending.effect;
}
