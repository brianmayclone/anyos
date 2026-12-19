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
