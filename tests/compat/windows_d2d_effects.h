// SPDX-License-Identifier: MIT
// Use the public Win64 factory ABI with independent application metadata.
static const unsigned test_effect_id[4] = {0x9fe48c74,0x43185c89,0xa9d1398e,0x32d20046};
static const unsigned stream_effect_id[4] = {0xb1817ac8,0x4c0a9432,0xa7fbffad,0x64062536};
static const uint16_t test_schema[] =
    L"<?xml version='1.0'?><Effect>"
    L"<Property name='DisplayName' type='string' value='Intensity &amp; light'/>"
    L"<Property name='Author' type='string' value='Example'/>"
    L"<Property name='Category' type='string' value='Test'/>"
    L"<Property name='Description' type='string' value='Read and write intensity'/>"
    L"<Inputs><Input name='Source'/></Inputs>"
    L"<Property name='Intensity' type='float'><Property name='Default' type='float' value='0'/></Property>"
    L"</Effect>";
static unsigned test_creator(D2Object **out) { *out = NULL; return 0x80004005; }
static unsigned test_set(D2Object *o, const void *value, unsigned size) {
    (void)o; (void)value; (void)size;
    return 0x80004005;
}
typedef struct { void **v; unsigned offset; } TestXmlStream;
static unsigned read_schema(TestXmlStream *s, unsigned char *data, unsigned capacity, unsigned *n) {
    unsigned length = sizeof(test_schema);
    *n = 0;
    while (*n < capacity && *n < 13 && s->offset < length) {
        unsigned offset = s->offset++;
        data[(*n)++] = offset == 0 ? 255 : offset == 1 ? 254 :
            ((const unsigned char *)test_schema)[offset - 2];
    }
    return s->offset == length;
}
static int test_factory_registration(D2Object *f, D2Object *other) {
    unsigned (*reg)(D2Object *,const unsigned *,const void *,const void *,unsigned,void *) =
        D2_FN(f,23,unsigned,const unsigned *,const void *,const void *,unsigned,void *);
    unsigned (*stream)(D2Object *,const unsigned *,const void *,const void *,unsigned,void *) =
        D2_FN(f,22,unsigned,const unsigned *,const void *,const void *,unsigned,void *);
    unsigned (*unreg)(D2Object *,const unsigned *) = D2_FN(f,24,unsigned,const unsigned *);
    unsigned (*list)(D2Object *,unsigned *,unsigned,unsigned *,unsigned *) =
        D2_FN(f,25,unsigned,unsigned *,unsigned,unsigned *,unsigned *);
    const void *binding[] = {L"Unknown", test_set, NULL};
    unsigned ids[4], n, initial, total;
    list(f, NULL, 0, NULL, &initial);
    if (!reg(f,test_effect_id,L"<Effect/>",NULL,0,test_creator) ||
        !reg(f,test_effect_id,L"<Effect>",NULL,0,test_creator) ||
        !reg(f,test_effect_id,test_schema,binding,1,test_creator)) return 0;
    binding[0] = L"Intensity";
    if (reg(f,test_effect_id,test_schema,binding,1,test_creator) ||
        reg(f,test_effect_id,test_schema,binding,1,test_creator)) return 0;
    static void *methods[] = {NULL,NULL,NULL,read_schema};
    TestXmlStream reader; reader.v = methods; reader.offset = 0;
    if (stream(f,stream_effect_id,&reader,binding,1,test_creator) ||
        unreg(f,test_effect_id) ||
        list(f,ids,1,&n,&total) != 0x8007007a || n != 1 || total != initial + 2 ||
        !unreg(other,test_effect_id)) return 0;
    list(other,NULL,0,&n,&total);
    if (n || total != initial || unreg(f,test_effect_id) ||
        !unreg(f,test_effect_id) || unreg(f,stream_effect_id)) return 0;
    list(f,NULL,0,&n,&total);
    return !n && total == initial;
}

static int test_effects(D2Object *ctx) {
    static const unsigned transform[] = {0xe8467b04,0x4b8aec61,0xd7d4deb5,0x5aeaeb3d};
    static const unsigned atlas[] = {0x913e2be4,0x4fe2fdcf,0x5424f0a5,0x08f44ff1};
    static const unsigned image_id[] = {0x65019f75,0x497c8da2,0xa3df2cb3,0xe6ed484e};
    D2Object *a, *b, *image, *copy, *f, *properties;
    unsigned (*make)(D2Object *,const unsigned *,D2Object **) =
        D2_FN(ctx,63,unsigned,const unsigned *,D2Object **);
    if (!make(ctx,test_effect_id,&a) || a || make(ctx,transform,&a) || make(ctx,atlas,&b))
        return 0;
    float m[16];
    if (D2_FN(a,3,unsigned)(a) != 3 || D2_FN(a,6,unsigned,unsigned)(a,2) != 16 ||
        D2_FN(a,7,unsigned,const uint16_t *)(a,L"TransformMatrix") != 2 ||
        D2_FN(a,12,unsigned,unsigned)(a,2) != sizeof m ||
        D2_FN(a,11,unsigned,unsigned,unsigned,void *,unsigned)(a,2,16,m,sizeof m))
        return 0;
    for (unsigned i = 0; i < 16; ++i) if (m[i] != (float)(i%5==0)) return 0;
    m[12] = 4;
    if (!D2_FN(a,9,unsigned,unsigned,unsigned,void *,unsigned)(a,2,5,m,sizeof m) ||
        D2_FN(a,8,unsigned,const void *,unsigned,void *,unsigned)(a,L"TransformMatrix",0,m,sizeof m))
        return 0;
    m[12] = 0;
    if (D2_FN(a,11,unsigned,unsigned,unsigned,void *,unsigned)(a,2,0,m,sizeof m) || m[12] != 4 ||
        D2_FN(b,17,unsigned)(b) != 1 || !D2_FN(b,15,unsigned,unsigned)(b,2)) return 0;
    D2_FN(ctx,3,void,D2Object **)(ctx,&f);
    if (D2_FN(f,26,unsigned,const unsigned *,D2Object **)(f,atlas,&properties) ||
        D2_FN(properties,3,unsigned)(properties) != 2 || D2_DROP(properties)) return 0;
    D2_DROP(f);
    D2_FN(a,18,void,D2Object **)(a,&image);
    if (D2_QUERY(image,image_id,&copy) || copy != image) return 0;
    D2_DROP(copy);
    D2_FN(b,14,void,unsigned,D2Object *,unsigned)(b,0,image,1);
    D2_DROP(image);
    D2_DROP(a);
    D2_FN(b,16,void,unsigned,D2Object **)(b,0,&copy);
    if (copy != image || D2_DROP(b) || D2_DROP(copy)) return 0;
    return 1;
}

// An application-supplied effect. It keeps its context through unregister,
// binds a float property, tests pass-through, then installs one blend node.
static D2Object *held_context;
static unsigned author_refs;
static float intensity;
static unsigned author_level; // feature level of the device in use
static unsigned test_impl_drop(D2Object *self) {
    (void)self;
    if (!--author_refs && held_context) {
        D2_DROP(held_context);
        held_context = NULL;
    }
    return author_refs;
}
static unsigned test_impl_init(D2Object *self, D2Object *context, D2Object *graph) {
    (void)self;
    float x = 0, y = 0;
    unsigned levels[] = {0xb000,0x9100}, maximum = 0;
    D2_FN(context,3,void,float *,float *)(context,&x,&y);
    if (x != 96 || y != 96 ||
        D2_FN(context,5,unsigned,unsigned *,unsigned,unsigned *)(context,levels,2,&maximum) ||
        maximum != author_level || D2_FN(graph,3,unsigned)(graph) != 1 ||
        !D2_FN(graph,11,unsigned,unsigned)(graph,1) || D2_FN(graph,11,unsigned,unsigned)(graph,0))
        return 0x80004005;
    static const unsigned node_iid[] = {0xb2efe1e7,0x4102729f,0x5f509f94,0x66f61ba2};
    static unsigned desc[10] = {2,6,1,2,6,1,0,0,0,0};
    D2Object *node, *other;
    unsigned readback[10];
    unsigned (*make)(D2Object *,unsigned,void *,D2Object **) =
        D2_FN(context,7,unsigned,unsigned,void *,D2Object **);
    if (!make(context,0,desc,&node) || node || make(context,2,desc,&node) ||
        D2_FN(node,3,unsigned)(node) != 2 ||
        !D2_FN(graph,4,unsigned,D2Object *)(graph,node) || D2_DROP(node))
        return 0x80004005;
    if (make(context,1,desc,&node) || D2_QUERY(node,node_iid,&other) || other != node ||
        D2_DROP(other) != 1 || D2_FN(node,4,unsigned,unsigned,unsigned)(node,1,4))
        return 0x80004005;
    D2_FN(node,7,void,void *)(node,readback);
    for (unsigned i = 0; i < 10; ++i) if (readback[i] != desc[i]) return 0x80004005;
    readback[1] = 1;
    D2_FN(node,6,void,void *)(node,readback);
    readback[1] = 0;
    D2_FN(node,7,void,void *)(node,readback);
    if (readback[1] != 1 || D2_FN(graph,4,unsigned,D2Object *)(graph,node) || D2_DROP(node) != 1)
        return 0x80004005;
    D2_FN(context,1,unsigned)(context);
    held_context = context;
    return 0;
}
static unsigned test_impl_create(D2Object **out) {
    static void *methods[] = {NULL,NULL,test_impl_drop,test_impl_init};
    static D2Object object = {methods};
    *out = &object;
    ++author_refs;
    return 0;
}
static unsigned test_impl_set(D2Object *self, const float *data, unsigned size) {
    if (!self || size != 4) return 0x80070057;
    intensity = *data;
    return 0;
}
static unsigned test_impl_get(D2Object *self, float *data, unsigned size, unsigned *actual) {
    if (!self || size < 4) return 0x80070057;
    if (actual) *actual = 4;
    *data = intensity;
    return 0;
}
static int test_custom_effect(D2Object *ctx) {
    D2Object *f, *effect, *other;
    D2_FN(ctx,3,void,D2Object **)(ctx,&f);
    void *binding[] = {L"Intensity",test_impl_set,test_impl_get};
    if (D2_FN(f,23,unsigned,const void *,const void *,const void *,unsigned,void *)
        (f,test_effect_id,test_schema,binding,1,test_impl_create)) return 0;
    binding[1] = NULL;
    if (D2_FN(ctx,63,unsigned,const void *,D2Object **)(ctx,test_effect_id,&effect) ||
        !held_context || author_refs != 1 ||
        D2_FN(f,24,unsigned,const void *)(f,test_effect_id) ||
        D2_FN(ctx,63,unsigned,const void *,D2Object **)(ctx,test_effect_id,&other) != 0x88990028 ||
        other) return 0;
    D2_DROP(f);
    float value = 0.75f, result = 0;
    if (D2_FN(effect,8,unsigned,const void *,unsigned,float *,unsigned)
            (effect,L"Intensity",5,&value,4) ||
        D2_FN(effect,11,unsigned,unsigned,unsigned,float *,unsigned)(effect,0,5,&result,4) ||
        result != value || D2_DROP(effect) || held_context || author_refs) return 0;
    return 1;
}
