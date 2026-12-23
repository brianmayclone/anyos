// SPDX-License-Identifier: MIT
// IWICPixelFormatInfo for the formats of this component and
// IWICBitmapDecoderInfo of its PNG decoder.
typedef struct {
    Object base;
    Guid id; // of the component: a pixel format or the decoder
} Info;
static const void *const pixel_info_methods[16], *const decoder_info_methods[26];
static const Guid png_decoder = {0x389ea17b,0x5078,0x4cde,{0xb6,0xef,0x25,0xc1,0x51,0x75,0xc7,0x51}};

static int info_id(Object *o, const Guid *id) {
    static const Guid component = {0x23bc3f0a,0x698b,0x4357,{0x88,0x6b,0xf2,0x4d,0x50,0x67,0x13,0x34}};
    static const Guid pixels = {0xe8eda601,0x3d48,0x431a,{0xab,0x44,0x69,0x05,0x9b,0xe8,0x8b,0xbe}};
    static const Guid codec = {0xe87a44c4,0xb76e,0x4c47,{0x8b,0x09,0x29,0x8e,0xb1,0x2a,0x27,0x14}};
    static const Guid decoder = {0xd8cd007f,0xd08f,0x4191,{0x9b,0xfc,0x23,0x6e,0xa7,0xf0,0xe4,0xb5}};
    if (o->v == pixel_info_methods) return same(id, &component) || same(id, &pixels);
    return o->v == decoder_info_methods && (same(id, &component) || same(id, &codec) || same(id, &decoder));
}
static Hr info_create(const void *const *methods, const Guid *id, Info **out) {
    *out = create(methods, sizeof **out);
    if (!*out) return MEMORY;
    (*out)->id = *id;
    return 0;
}
static Hr component_info(Object *f, const Guid *id, Info **out) {
    (void)f;
    if (!out) return POINTER;
    *out = NULL;
    if (!id) return INVALID;
    if (same(id, &png_decoder)) return info_create(decoder_info_methods, id, out);
    return pixel_size(id) ? info_create(pixel_info_methods, id, out) : 0x88982f50u; // COMPONENTNOTFOUND
}
static Hr decoder_info(Decoder *d, Info **out) {
    (void)d;
    return out ? info_create(decoder_info_methods, &png_decoder, out) : POINTER;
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
    *out = o->base.v == decoder_info_methods ? 1 : 0x20; // WICDecoder, WICPixelFormat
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
    return info_text(o->base.v == decoder_info_methods ? "PNG Decoder" : "Pixel Format", cap, out, actual);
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
    (void)o;
    return container_format(NULL, out);
}
static Hr codec_formats(Info *o, unsigned cap, Guid *out, unsigned *actual) {
    static const Guid bgra = {0x6fddc324,0x4e03,0x4bfe,{0xb1,0x85,0x3d,0x77,0x76,0x8d,0xc9,15}};
    (void)o;
    if (!actual) return INVALID;
    *actual = 1;
    if (!out) return cap ? INVALID : 0;
    if (!cap) return SMALL;
    *out = bgra;
    return 0;
}
static Hr codec_none(Info *o, unsigned cap, uint16_t *out, unsigned *actual) {
    (void)o;
    return info_text("", cap, out, actual);
}
static Hr codec_mime(Info *o, unsigned cap, uint16_t *out, unsigned *actual) {
    (void)o;
    return info_text("image/png", cap, out, actual);
}
static Hr codec_extension(Info *o, unsigned cap, uint16_t *out, unsigned *actual) {
    (void)o;
    return info_text(".png", cap, out, actual);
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
static Hr codec_match(Info *o, const uint16_t *mime, int *out) {
    static const char own[] = "image/png";
    (void)o;
    if (!mime || !out) return INVALID;
    unsigned i = 0;
    while (own[i] && (mime[i] | (mime[i] >= 'A' && mime[i] <= 'Z' ? 32 : 0)) == own[i]) ++i;
    *out = !own[i] && !mime[i];
    return 0;
}
#define INFO query, retain, release, info_type, info_clsid, info_signing, info_author, info_vendor, \
    info_version, info_version, info_name
static const void *const pixel_info_methods[] = {
    INFO, info_clsid, pixel_context, pixel_bits, pixel_count, pixel_mask
};
static const void *const decoder_info_methods[] = {
    INFO, codec_container, codec_formats, codec_none, codec_none, codec_none, codec_mime, codec_extension,
    codec_no, codec_no, codec_yes, codec_no, codec_match,
    NO(5), NO(3), NO(2) // GetPatterns, MatchesPattern, CreateInstance
};
#undef INFO
