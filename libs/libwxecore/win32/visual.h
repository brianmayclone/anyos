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
    Visual *next_user;
    Size2 size, relative_size;
    Vec3 offset, relative_offset;
    float opacity;
    u32 count;
    u8 visible;
};

// Windows.UI.Color is four bytes (A, R, G, B) by value.
typedef struct CompositionBrush CompositionBrush;
typedef struct BrushInput {
    CompositionBrush *owner;
    Object *value; // Retain the supplied ICompositionBrush.
    struct BrushInput *next;
} BrushInput;
struct CompositionBrush {
    Object base;
    u32 color;
    Visual *users;
    BrushInput *dependents; // Non-owning links for mask and source changes.
    BrushInput mask, source;
    Object *surface;
    CompositionBrush *next_surface;
    u32 interpolation, stretch;
    float horizontal, vertical;
};
static void unlink_input(BrushInput *input) {
    if (!input->value) return;
    CompositionBrush *b = (CompositionBrush *)input->value->snapshot;
    BrushInput **pos = &b->dependents;
    while (*pos && *pos != input) pos = &(*pos)->next;
    if (*pos) *pos = input->next;
    release(input->value);
    *input = (BrushInput){0};
}
static u32 brush_color(CompositionBrush *b) {
    return __atomic_load_n(&b->color, __ATOMIC_ACQUIRE);
}
static u32 brush_pixel(CompositionBrush *b) {
    if (b->base.kind == COLOR_BRUSH) return brush_color(b);
    if (!b->mask.value || !b->source.value) return 0;
    u32 src = brush_color((CompositionBrush *)b->source.value->snapshot);
    u32 mask = brush_color((CompositionBrush *)b->mask.value->snapshot);
    return (src & ~255u) | (((src & 255) * (mask & 255) + 127) / 255);
}
typedef struct {
    u32 parent;
    float x, y, rx, ry, w, h, rw, rh, opacity;
    u32 color;
} SpritePacket;
_Static_assert(sizeof(SpritePacket) == 44, "CHILD_SPRITES packet");
void wxe_publish_visual(uintptr_t, void *, uintptr_t, const void *);

static int surface_packet(CompositionBrush *, SpritePacket *, u32 *);
static Visual *visual_node(Object *);
static void publish_target(DesktopTarget *target) {
    // Preorder snapshot. Index zero is the host viewport. No recursion on
    // untrusted visual depths, and no truncated trees on overflow.
    SpritePacket *items = malloc(256 * sizeof(*items));
    if (!items) return;
    u32 n = 0;
    int painted = 0, complete = 1;
    Visual *const trees[] = {target->plate, visual_node(target->root)};
    for (int tree = 0; tree < 2 && complete; ++tree) {
        Visual *node = trees[tree];
        u32 parent = 0;
        while (node && n < 256) {
            u32 index = ++n;
            SpritePacket *item = &items[index - 1];
            *item = (SpritePacket){parent, node->offset.x, node->offset.y,
                node->relative_offset.x, node->relative_offset.y, node->size.x, node->size.y,
                node->relative_size.x, node->relative_size.y, node->visible ? node->opacity : 0, 0};
            if (node->brush) {
                CompositionBrush *b = (CompositionBrush *)node->brush->snapshot;
                if (!surface_packet(b, item, &n)) break;
                painted |= (item->color >> 24) | (item->parent >> 31);
            }
            if (node->bottom) {
                parent = index;
                node = node->bottom;
                continue;
            }
            while (node && !node->next) {
                node = node->parent;
                if (parent) parent = items[parent - 1].parent & 0xffff;
            }
            if (node) node = node->next;
        }
        complete = !node;
    }
    wxe_publish_visual(target->hwnd, target, painted && complete ? n : 0, items);
    free(items);
}
static void refresh_visual(Visual *node) {
    while (node->parent) node = node->parent;
    if (node->target) publish_target(node->target);
}

static void drop_brush(Visual *node) {
    if (!node->brush) return;
    CompositionBrush *b = (CompositionBrush *)node->brush->snapshot;
    Visual **user = &b->users;
    while (*user && *user != node) user = &(*user)->next_user;
    if (*user) *user = node->next_user;
    node->next_user = NULL;
    release(node->brush);
    node->brush = NULL;
}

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
    drop_brush(p);
}
static u32 __stdcall clear_visuals(Object *o) {
    Visual *p = (Visual *)o->snapshot;
    while (p->bottom) unlink_visual(p->bottom);
    refresh_visual(p);
    return 0;
}
static u32 __stdcall remove_visual(Object *o, Object *item) {
    Visual *child = visual_node(item);
    if (!child || child->parent != (Visual *)o->snapshot) return BAD_ARG;
    unlink_visual(child);
    refresh_visual((Visual *)o->snapshot);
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
    refresh_visual(p);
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
    drop_brush(node);
    if (brush) {
        CompositionBrush *b = (CompositionBrush *)brush->snapshot;
        node->next_user = b->users;
        b->users = node;
        node->brush = brush;
    }
    refresh_visual(node);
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
        refresh_visual(visual_node(o)); \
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
    Object *root = target->root;
    visual_node(root)->target = NULL;
    target->root = NULL;
    publish_target(target);
    release(root);
}
// ICompositionSupportsSystemBackdrop: a brush that fills the window below the
// visuals. An internal sprite of the size of the window carries it.
static u32 set_backdrop(DesktopTarget *target, Object *brush) {
    if (!brush) {
        Visual *old = target->plate;
        target->plate = NULL;
        if (!old) return 0;
        old->target = NULL;
        release(&old->base);
        publish_target(target);
        return 0;
    }
    Visual *plate = target->plate;
    if (!plate) {
        void *made;
        u32 error = new_visual(target->base.snapshot, SPRITE, &made);
        if (error) return error;
        plate = made;
        plate->relative_size = (Size2){1, 1};
    }
    u32 error = set_sprite_brush(plate, brush);
    if (error) {
        if (!target->plate) release(&plate->base);
        return error;
    }
    target->plate = plate;
    plate->target = target;
    publish_target(target);
    return 0;
}
static u32 __stdcall target_backdrop(Object *link, Object **out) {
    if (!out) return POINTER;
    Visual *plate = ((DesktopTarget *)link->snapshot)->plate;
    *out = plate ? plate->brush : NULL;
    if (*out) retain(*out);
    return 0;
}
static u32 __stdcall put_target_backdrop(Object *link, Object *brush) {
    return set_backdrop((DesktopTarget *)link->snapshot, brush);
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
        refresh_visual(node);
    }
    return 0;
}
