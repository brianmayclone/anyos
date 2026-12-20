// SPDX-License-Identifier: MIT
// A parent owns one reference to each child. Parent and sibling pointers are
// non-owning, and are cleared before releasing any child or root reference.
typedef struct { float x, y; } Size2;
typedef struct { float x, y, z; } Vec3;
typedef struct Visual Visual;
struct Visual {
    Object base;
    Visual *parent, *prev, *next, *bottom, *top;
    DesktopTarget *target;
    Object *brush;
    Size2 size, relative_size;
    Vec3 offset, relative_offset;
    float opacity;
    u32 count;
    u8 visible;
};

static Visual *visual_node(Object *iface) {
    if (!iface) return NULL;
    // IContainerVisual is the primary interface on a container and a
    // secondary interface on a sprite. They share the same method table.
    if (iface->table == methods(VISUAL) || iface->table == methods(VISUAL2) ||
        (iface->table == methods(SPRITE_CONTAINER) && iface->kind == SPRITE_CONTAINER))
        iface = iface->snapshot;
    if (!iface || (iface->table != methods(CONTAINER) && iface->table != methods(SPRITE))) return NULL;
    return (Visual *)iface;
}

static u32 new_visual(Object *owner, u32 kind, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    Visual *node = HeapAlloc(GetProcessHeap(), 8, sizeof(*node));
    if (!node) return NOMEM;
    node->base = (Object){methods(kind), 1, kind, owner, NULL};
    retain(owner);
    node->visible = 1;
    node->opacity = 1.0f;
    *out = node;
    return 0;
}
static u32 __stdcall create_container(Object *o, void **out) { return new_visual(o, CONTAINER, out); }
static u32 __stdcall create_sprite(Object *o, void **out) { return new_visual(o, SPRITE, out); }
static u32 __stdcall visual_children(Object *o, void **out) {
    return make(VISUAL_LIST, &visual_node(o)->base, NULL, out);
}
static u32 __stdcall visual_count(Object *o, u32 *out) {
    if (!out) return POINTER;
    *out = ((Visual *)o->snapshot)->count;
    return 0;
}
static void unlink_visual(Visual *child) {
    Visual *p = child->parent;
    if (child->prev) child->prev->next = child->next;
    else p->bottom = child->next;
    if (child->next) child->next->prev = child->prev;
    else p->top = child->prev;
    --p->count;
    child->parent = child->prev = child->next = NULL;
    release(&child->base);
}
static void visual_cleanup(Visual *p) {
    while (p->bottom) unlink_visual(p->bottom);
    if (p->brush) release(p->brush);
}
static u32 __stdcall clear_visuals(Object *o) {
    Visual *p = (Visual *)o->snapshot;
    while (p->bottom) unlink_visual(p->bottom);
    return 0;
}
static u32 __stdcall remove_visual(Object *o, Object *item) {
    Visual *child = visual_node(item);
    if (!child || child->parent != (Visual *)o->snapshot) return BAD_ARG;
    unlink_visual(child);
    return 0;
}
static u32 insert_visual(Object *list, Object *item, Object *ref, int above) {
    Visual *p = (Visual *)list->snapshot, *child = visual_node(item), *peer = visual_node(ref);
    if (!child || child->parent || child->target || child->base.snapshot != p->base.snapshot ||
        (ref && (!peer || peer->parent != p))) return BAD_ARG;
    for (Visual *ancestor = p; ancestor; ancestor = ancestor->parent)
        if (ancestor == child) return BAD_ARG;
    Visual *next = above ? (peer ? peer->next : NULL) : (peer ? peer : p->bottom);
    Visual *prev = next ? next->prev : p->top;
    retain(&child->base);
    child->parent = p;
    child->prev = prev;
    child->next = next;
    if (prev) prev->next = child;
    else p->bottom = child;
    if (next) next->prev = child;
    else p->top = child;
    ++p->count;
    return 0;
}
static u32 __stdcall visual_above(Object *o, Object *item, Object *ref) {
    return ref ? insert_visual(o, item, ref, 1) : BAD_ARG;
}
static u32 __stdcall visual_below(Object *o, Object *item, Object *ref) {
    return ref ? insert_visual(o, item, ref, 0) : BAD_ARG;
}
static u32 __stdcall visual_top(Object *o, Object *item) { return insert_visual(o, item, NULL, 1); }
static u32 __stdcall visual_bottom(Object *o, Object *item) { return insert_visual(o, item, NULL, 0); }
static u32 __stdcall visual_parent(Object *o, void **out) {
    if (!out) return POINTER;
    Visual *p = visual_node(o)->parent;
    *out = NULL;
    return p ? query(&p->base, &iid[CONTAINER], out) : 0;
}
static u32 __stdcall sprite_brush(Visual *node, Object **out) {
    if (!out) return POINTER;
    *out = node->brush;
    if (*out) retain(*out);
    return 0;
}
static u32 __stdcall set_sprite_brush(Visual *node, Object *brush) {
    if (brush) {
        if (brush->table != methods(BASE_BRUSH) || brush->snapshot->snapshot != node->base.snapshot)
            return BAD_ARG;
        retain(brush);
    }
    if (node->brush) release(node->brush);
    node->brush = brush;
    return 0;
}

#define VISUAL_PROPERTY(name, T, valid) \
    static u32 get_##name(Object *o, T *out) { \
        if (!out) return POINTER; \
        *out = visual_node(o)->name; \
        return 0; \
    } \
    static u32 put_##name(Object *o, T value) { \
        if (!(valid)) return BAD_ARG; \
        visual_node(o)->name = value; \
        return 0; \
    }
VISUAL_PROPERTY(visible, u8, value <= 1)
VISUAL_PROPERTY(opacity, float, value >= 0 && value <= 1)
VISUAL_PROPERTY(size, Size2, value.x >= 0 && value.y >= 0 && __builtin_isfinite(value.x) && __builtin_isfinite(value.y))
VISUAL_PROPERTY(offset, Vec3, __builtin_isfinite(value.x) && __builtin_isfinite(value.y) && __builtin_isfinite(value.z))
VISUAL_PROPERTY(relative_size, Size2, __builtin_isfinite(value.x) && __builtin_isfinite(value.y))
VISUAL_PROPERTY(relative_offset, Vec3, __builtin_isfinite(value.x) && __builtin_isfinite(value.y) && __builtin_isfinite(value.z))
#undef VISUAL_PROPERTY
static u32 unsupported_visual(Object *o, ...) { (void)o; return NOT_IMPL; }

static void detach_root(DesktopTarget *target) {
    if (!target->root) return;
    visual_node(target->root)->target = NULL;
    release(target->root);
    target->root = NULL;
}
static u32 __stdcall set_target_root(Object *link, Object *root) {
    DesktopTarget *target = (DesktopTarget *)link->snapshot;
    if (root == target->root) return 0;
    Visual *node = visual_node(root);
    if (root && (!node || node->parent || node->target || node->base.snapshot != target->base.snapshot))
        return BAD_ARG;
    detach_root(target);
    if (root) {
        retain(root);
        node->target = target;
        target->root = root;
    }
    return 0;
}
