// SPDX-License-Identifier: MIT
// IWICPixelFormatInfo for the formats of this component, and the codec
// information of its decoders and its PNG encoder.
typedef struct {
    Object base;
    Guid id; // of the component: a pixel format or a codec
    const Codec *codec;
} Info;
static const void *const pixel_info_methods[16], *const decoder_info_methods[26], *const encoder_info_methods[24];

static int info_id(Object *o, const Guid *id) {
    static const Guid component = {0x23bc3f0a,0x698b,0x4357,{0x88,0x6b,0xf2,0x4d,0x50,0x67,0x13,0x34}};
    static const Guid pixels = {0xe8eda601,0x3d48,0x431a,{0xab,0x44,0x69,0x05,0x9b,0xe8,0x8b,0xbe}};
    static const Guid codec = {0xe87a44c4,0xb76e,0x4c47,{0x8b,0x09,0x29,0x8e,0xb1,0x2a,0x27,0x14}};
    static const Guid decoder = {0xd8cd007f,0xd08f,0x4191,{0x9b,0xfc,0x23,0x6e,0xa7,0xf0,0xe4,0xb5}};
    static const Guid encoder = {0x94c9b4ee,0xa09f,0x4f92,{0x8a,0x1e,0x4a,0x9b,0xce,0x7e,0x76,0xfb}};
    if (o->v == pixel_info_methods) return same(id, &component) || same(id, &pixels);
    if (o->v != decoder_info_methods && o->v != encoder_info_methods) return 0;
    return same(id, &component) || same(id, &codec) || same(id, o->v == decoder_info_methods ? &decoder : &encoder);
}
static Hr info_create(const void *const *methods, const Guid *id, const Codec *codec, Info **out) {
    *out = create(methods, sizeof **out);
    if (!*out) return MEMORY;
    (*out)->id = *id;
    (*out)->codec = codec;
    return 0;
}
static Hr component_info(Object *f, const Guid *id, Info **out) {
    (void)f;
    if (!out) return POINTER;
    *out = NULL;
    if (!id) return INVALID;
    for (unsigned i = 0; i < sizeof codecs / sizeof *codecs; ++i)
        if (same(id, &codecs[i].clsid)) return info_create(decoder_info_methods, id, codecs + i, out);
    if (same(id, &wxe_png_encoder)) return wxe_wic_encoder_info((void **)out);
    return pixel_size(id) ? info_create(pixel_info_methods, id, NULL, out) : NO_COMPONENT;
}
static Hr decoder_info(Decoder *d, Info **out) {
    return out ? info_create(decoder_info_methods, &d->codec->clsid, d->codec, out) : POINTER;
}

Hr wxe_wic_encoder_info(void **out) {
    return out ? info_create(encoder_info_methods, &wxe_png_encoder, codecs + PNG, (Info **)out) : POINTER;
}

// Texts are ASCII. The length includes the terminator.
static Hr info_text(const char *text, unsigned cap, uint16_t *out, unsigned *actual) {
    unsigned n = 0;
    if (!actual) return INVALID;
    while (text[n]) ++n;
    *actual = n + 1;
    if (!out) return cap ? INVALID : 0;
    if (cap <= n) return SMALL;
    for (unsigned i = 0; i <= n; ++i) out[i] = (uint8_t)text[i];
    return 0;
}
static Hr info_type(Info *o, unsigned *out) {
    if (!out) return INVALID;
    // WICDecoder, WICEncoder, WICPixelFormat
    *out = o->base.v == decoder_info_methods ? 1 : o->base.v == encoder_info_methods ? 2 : 0x20;
    return 0;
}
static Hr info_clsid(Info *o, Guid *out) {
    if (!out) return INVALID;
    *out = o->id;
    return 0;
}
static Hr info_signing(Info *o, unsigned *out) {
    (void)o;
    if (!out) return INVALID;
    *out = 4; // WICComponentUnsigned
    return 0;
}
static Hr info_vendor(Info *o, Guid *out) {
    (void)o;
    if (!out) return INVALID;
    *out = (Guid){0};
    return 0;
}
static Hr info_author(Info *o, unsigned cap, uint16_t *out, unsigned *actual) {
    (void)o;
    return info_text("anyOS contributors", cap, out, actual);
}
static Hr info_version(Info *o, unsigned cap, uint16_t *out, unsigned *actual) {
    (void)o;
    return info_text("1.0.0.0", cap, out, actual);
}
static Hr info_name(Info *o, unsigned cap, uint16_t *out, unsigned *actual) {
    if (!o->codec) return info_text("Pixel Format", cap, out, actual);
    char text[] = "??? Decoder";
    for (unsigned i = 0; i < 3; ++i) text[i] = o->codec->name[i];
    if (o->base.v == encoder_info_methods) text[4] = 'E', text[5] = 'n';
    return info_text(text, cap, out, actual);
}

static Hr pixel_context(Info *o, void **out) { (void)o; (void)out; return unsupported(); }
static Hr pixel_bits(Info *o, unsigned *out) {
    if (!out) return INVALID;
    *out = pixel_size(&o->id) * 8;
    return 0;
}
static unsigned pixel_channels(const Info *o) { return layout(&o->id).alpha ? 4 : 3; }
static Hr pixel_count(Info *o, unsigned *out) {
    if (!out) return INVALID;
    *out = pixel_channels(o);
    return 0;
}
// Channels follow the order of the bytes.
static Hr pixel_mask(Info *o, unsigned channel, unsigned cap, uint8_t *out, unsigned *actual) {
    unsigned size = pixel_size(&o->id);
    if (!actual || channel >= pixel_channels(o)) return INVALID;
    *actual = size;
    if (!out) return cap ? INVALID : 0;
    if (cap < size) return SMALL;
    for (unsigned i = 0; i < size; ++i) out[i] = i == channel ? 255 : 0;
    return 0;
}

static Hr codec_container(Info *o, Guid *out) {
    if (!out) return INVALID;
    *out = o->codec->container;
    return 0;
}
static Hr codec_formats(Info *o, unsigned cap, Guid *out, unsigned *actual) {
    static const Guid bgra = {0x6fddc324,0x4e03,0x4bfe,{0xb1,0x85,0x3d,0x77,0x76,0x8d,0xc9,15}};
    if (!actual) return INVALID;
    *actual = 1;
    if (!out) return cap ? INVALID : 0;
    if (!cap) return SMALL;
    *out = bgra;
    if (o->codec == codecs + BMP) out->d[7] = 14;
    return 0;
}
static Hr codec_none(Info *o, unsigned cap, uint16_t *out, unsigned *actual) {
    (void)o;
    return info_text("", cap, out, actual);
}
static Hr codec_mime(Info *o, unsigned cap, uint16_t *out, unsigned *actual) {
    return info_text(o->codec->mime, cap, out, actual);
}
static Hr codec_extension(Info *o, unsigned cap, uint16_t *out, unsigned *actual) {
    return info_text(o->codec->extension, cap, out, actual);
}
static Hr codec_no(Info *o, int *out) {
    (void)o;
    if (!out) return INVALID;
    *out = 0;
    return 0;
}
static Hr codec_yes(Info *o, int *out) {
    (void)o;
    if (!out) return INVALID;
    *out = 1;
    return 0;
}
static Hr codec_frames(Info *o, int *out) {
    if (!out) return INVALID;
    *out = o->codec->frames;
    return 0;
}
// The types are separated by commas.
static Hr codec_match(Info *o, const uint16_t *mime, int *out) {
    if (!mime || !out) return INVALID;
    *out = 0;
    for (const char *own = o->codec->mime;; ++own) {
        unsigned i = 0;
        while (own[i] && own[i] != ',' && (mime[i] | (mime[i] >= 'A' && mime[i] <= 'Z' ? 32 : 0)) == own[i]) ++i;
        if ((!own[i] || own[i] == ',') && !mime[i]) *out = 1;
        while (*own && *own != ',') ++own;
        if (!*own) return 0;
    }
}
#define INFO query, retain, release, info_type, info_clsid, info_signing, info_author, info_vendor, \
    info_version, info_version, info_name
static const void *const pixel_info_methods[] = {
    INFO, info_clsid, pixel_context, pixel_bits, pixel_count, pixel_mask
};
#define CODEC INFO, codec_container, codec_formats, codec_none, codec_none, codec_none, codec_mime, codec_extension, \
    codec_no, codec_no, codec_yes, codec_frames, codec_match
static const void *const decoder_info_methods[] = {
    CODEC,
    NO(5), NO(3), NO(2) // GetPatterns, MatchesPattern, CreateInstance
};
static const void *const encoder_info_methods[] = {CODEC, NO(2)}; // CreateInstance
#undef CODEC
#undef INFO
