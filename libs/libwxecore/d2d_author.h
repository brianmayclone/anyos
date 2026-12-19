// SPDX-License-Identifier: MIT
// Custom effect initialization. The application may retain the context and
// graph beyond Initialize. Neither object holds a reference to its effect.
#pragma once
static const Guid author_id = {0x3d9f916b,0x27dc,0x4ad7,{0xb4,0xf1,0x64,0x94,0x53,0x40,0xf5,0x63}};
static const Guid graph_id = {0x13d29038,0xc3e6,0x4034,{0x90,0x81,0x13,0xb5,0x3a,0x41,0x79,0x92}};
typedef struct {
    Object base;
    Device *device;
    Point dpi;
} Author;
struct Graph {
    Object base;
    unsigned inputs, passthrough;
    Surface *node;
};
static const void *const author_methods[24], *const graph_methods[12];
static Hr author_query(Object *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    const Guid *id = o->methods == graph_methods ? &graph_id : &author_id;
    if (!iid || !(same(iid,id) || same(iid,&unknown))) return NO_INTERFACE;
    *out = o;
    retain(o);
    return 0;
}
static unsigned author_release(Object *o) {
    unsigned n = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    if (o->methods == graph_methods) {
        Surface *node = ((Graph *)o)->node;
        if (node) SURFACE_FN(node,2)(node);
    } else release(&((Author *)o)->device->base);
    release(&o->owner->base);
    HeapFree(GetProcessHeap(),0,o);
    return 0;
}
static void author_dpi(Author *a, float *x, float *y) {
    if (x) *x = a->dpi.x;
    if (y) *y = a->dpi.y;
}
static Hr author_effect(Author *a, const Guid *id, Effect **out) {
    return make_effect(a->base.owner,a->device,a->dpi,id,out);
}
static Hr author_feature(Author *a, const unsigned *levels, unsigned count, unsigned *out) {
    // Query the actual underlying D3D11 device, including external DXGI surfaces.
    static const Guid d3d11_id = {0xdb6f6ddb,0xac77,0x4e88,{0x82,0x53,0x81,0x9d,0xf9,0xbb,0xf1,0x40}};
    if (!levels || !count || !out) return BAD_ARG;
    *out = 0;
    Surface *d = a->device->dxgi, *device = NULL;
    Hr hr = SURFACE_FN(d,0,const Guid *,Surface **)(d,&d3d11_id,&device);
    if (hr || !device) return UNSUPPORTED;
    unsigned maximum = SURFACE_FN(device,37)(device);
    SURFACE_FN(device,2)(device);
    for (unsigned i = 0; i < count; ++i)
        if (levels[i] <= maximum && levels[i] > *out) *out = levels[i];
    return *out ? 0 : 0x88990026;
}
static Hr author_shader(Author *a, const Guid *id, const uint8_t *bytes, unsigned size) {
    (void)a;
    if (!id || !bytes || !size) return BAD_ARG;
    return UNSUPPORTED;
}
static int author_has_shader(Author *a, const Guid *id) { (void)a; (void)id; return 0; }
static int author_precision(Author *a, unsigned precision) { (void)a; return precision == 1; }
static Hr author_texture(Author *a, const Guid *id, const void *p, const void *data,
                         const void *strides, unsigned bytes, void **out) {
    (void)id; (void)p; (void)data; (void)strides; (void)bytes;
    return absent(a,out);
}
typedef struct {
    unsigned src, dst, op, src_alpha, dst_alpha, op_alpha;
    float factor[4];
} FxBlendDesc;
_Static_assert(sizeof(FxBlendDesc) == 40, "D2D1_BLEND_DESCRIPTION");
typedef struct {
    Object base;
    unsigned inputs, precision, depth, cached;
    FxBlendDesc desc;
} BlendNode;
static Hr node_query(BlendNode *n, const Guid *iid, void **out) {
    static const Guid node = {0xb2efe1e7,0x729f,0x4102,{0x94,0x9f,0x50,0x5f,0xa2,0x1b,0xf6,0x66}};
    static const Guid concrete = {0x1a799d8a,0x69f7,0x4e4c,{0x9f,0xed,0x43,0x7c,0xcc,0x66,0x84,0xcc}};
    static const Guid blend = {0x63ac0b32,0xba44,0x450f,{0x88,6,0x7f,0x4c,0xa1,0xff,0x2f,0x1b}};
    if (!out) return POINTER;
    *out = NULL;
    if (!iid || !(same(iid,&unknown) || same(iid,&node) ||
                  same(iid,&concrete) || same(iid,&blend))) return NO_INTERFACE;
    *out = n;
    retain(&n->base);
    return 0;
}
static unsigned node_drop(BlendNode *n) {
    unsigned refs = __atomic_sub_fetch(&n->base.refs,1,__ATOMIC_ACQ_REL);
    if (!refs) {
        release(&n->base.owner->base);
        HeapFree(GetProcessHeap(),0,n);
    }
    return refs;
}
static unsigned node_inputs(BlendNode *n) { return n->inputs; }
static Hr node_buffer(BlendNode *n, unsigned precision, unsigned depth) {
    if (precision > 1 || (depth && depth != 4)) return UNSUPPORTED;
    LOCK(n->base.owner);
    n->precision = precision;
    n->depth = depth;
    return 0;
}
static void node_cache(BlendNode *n, int value) {
    LOCK(n->base.owner);
    n->cached = !!value;
}
static void node_set(BlendNode *n, const FxBlendDesc *desc) {
    LOCK(n->base.owner);
    if (desc) n->desc = *desc;
}
static void node_get(BlendNode *n, FxBlendDesc *desc) {
    LOCK(n->base.owner);
    if (desc) *desc = n->desc;
}
static const void *const blend_node_methods[8] = {
    node_query, retain, node_drop, node_inputs, node_buffer, node_cache, node_set, node_get
};
static Hr author_blend(Author *a, unsigned count, const FxBlendDesc *desc, BlendNode **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!count || count > FX_MAX_INPUTS || !desc) return BAD_ARG;
    BlendNode *n = create(a->base.owner,blend_node_methods,sizeof *n);
    if (!n) return NO_MEMORY;
    n->inputs = count;
    n->desc = *desc;
    *out = n;
    return 0;
}
static const void *const author_methods[] = {
    author_query, retain, author_release, author_dpi, author_effect, author_feature,
    absent1, author_blend, absent2, absent1, absent1, author_shader, author_shader,
    author_shader, author_has_shader, author_texture, absent1, absent3, absent1,
    absent3, absent1, absent1, no_effect, author_precision
};
static unsigned graph_inputs(Graph *g) { return g->inputs; }
static void graph_assign(Graph *g, Surface *node, unsigned pass) {
    if (node) SURFACE_FN(node,1)(node);
    Surface *old;
    {
        LOCK(g->base.owner);
        old = g->node;
        g->node = node;
        g->passthrough = pass;
    }
    if (old) SURFACE_FN(old,2)(old);
}
static void graph_clear(Graph *g) { graph_assign(g,NULL,UINT32_MAX); }
static Hr graph_single(Graph *g, Surface *node) {
    if (!node || SURFACE_FN(node,3)(node) != g->inputs) return BAD_ARG;
    graph_assign(g,node,UINT32_MAX);
    return 0;
}
static Hr graph_pass(Graph *g, unsigned input) {
    if (input >= g->inputs) return BAD_ARG;
    graph_assign(g,NULL,input);
    return 0;
}
static const void *const graph_methods[] = {
    author_query, retain, author_release, graph_inputs, graph_single,
    no_effect, no_effect, no_effect, no_effect, no_effect, graph_clear, graph_pass
};
static Hr initialize_effect(Effect *e, Point dpi) {
    Hr hr = e->reg->creator(&e->impl);
    if (hr || !e->impl) return hr ? hr : NO_INTERFACE;
    Factory *f = e->base.owner;
    Graph *g = create(f,graph_methods,sizeof *g);
    if (!g) return NO_MEMORY;
    e->graph = g;
    g->inputs = e->input_count;
    g->passthrough = UINT32_MAX;
    Author *a = create(f,author_methods,sizeof *a);
    if (!a) return NO_MEMORY;
    a->device = e->device;
    retain(&a->device->base);
    a->dpi = dpi;
    hr = SURFACE_FN(e->impl,3,Author *,Graph *)(e->impl,a,g);
    author_release(&a->base);
    if (!hr && !g->node && g->passthrough >= g->inputs) return WRONG_STATE;
    return hr;
}
