// SPDX-License-Identifier: MIT
// PE32+: fonts inside documents (T2EMBED.DLL), in the form of the W3C note
// "Embedded OpenType". Numbers of its header are little-endian, those of the
// font big-endian. Font data stays uncompressed, which the format allows.
#include "calls64.h"
#include "font_embedding.h"
void *memcpy(void *, const void *, size_t);
void *memset(void *, int, size_t);

enum { SUBSET = 1, COMPRESSED = 4, SCRAMBLED = 0x10000000, SCRAMBLE = 0x50, EOT_MAGIC = 0x504c, FIXED = 82 };
enum { TAG_OS2 = 0x322f534f, TAG_HEAD = 0x64616568, TAG_NAME = 0x656d616e, NAMES = 4, NAME_MOST = 512 };
typedef u32 (*WriteStream)(void *, const void *, u32);
typedef u32 (*ReadStream)(void *, void *, u32);
typedef struct { u16 size, root_size; u16 *root; } EmbedInfo;

u32 GetFontData(Handle, u32, u32, void *, u32);
Handle AddFontMemResourceEx(const void *, u32, void *, u32 *);
int RemoveFontMemResourceEx(Handle);

static u32 be16(const u8 *p) { return (u32)p[0] << 8 | p[1]; }
static u32 be32(const u8 *p) { return be16(p) << 16 | be16(p + 2); }
static u32 le16(const u8 *p) { return p[0] | (u32)p[1] << 8; }
static u32 le32(const u8 *p) { return le16(p) | le16(p + 2) << 16; }
static void put16(u8 *p, u32 v) { p[0] = (u8)v, p[1] = (u8)(v >> 8); }
static void put32(u8 *p, u32 v) { put16(p, v), put16(p + 2, v >> 16); }
static void *allocate(size_t bytes) { return malloc(bytes); }
static void release(void *p) { free(p); }

// Every name follows as its size and its text, with two bytes before each.
static u32 store_names(Handle dc, u8 *out) {
    static const u8 wanted[NAMES] = {1, 2, 5, 4}; // family, style, version, full name
    u32 bytes = GetFontData(dc, TAG_NAME, 0, 0, 0), at = 0;
    u8 *names = bytes != 0xffffffffu && bytes >= 6 ? malloc(bytes) : 0;
    if (names && GetFontData(dc, TAG_NAME, 0, names, bytes) != bytes) free(names), names = 0;
    u32 count = names ? be16(names + 2) : 0, text = names ? be16(names + 4) : 0;
    for (u32 k = 0; k < NAMES; ++k) {
        const u8 *best = 0;
        for (u32 i = 0; i < count && 18 + 12 * i <= bytes; ++i) {
            const u8 *r = names + 6 + 12 * i;
            if (be16(r) != 3 || be16(r + 6) != wanted[k] || text + be16(r + 10) + be16(r + 8) > bytes) continue;
            if (!best || be16(r + 4) == 0x409) best = r;
        }
        u32 size = best ? be16(best + 8) & ~1u : 0;
        if (size > NAME_MOST) size = NAME_MOST;
        put16(out + at, size);
        for (u32 i = 0; i < size; i += 2) put16(out + at + 2 + i, be16(names + text + be16(best + 10) + i));
        at += 2 + size;
        put16(out + at, 0);
        at += 2;
    }
    if (names) free(names);
    return at; // ends with the padding before the root string
}
EXPORT int TTEmbedFont(Handle dc, u32 flags, u32 charset, u32 *rights, u32 *status, WriteStream write, void *stream, const u16 *characters,
                       u16 count, u16 language, const EmbedInfo *info) {
    u8 os2[86], head[54];
    if (!rights) return 0x116; // E_PRIVSTATUSINVALID
    if (!status) return 0x115; // E_STATUSINVALID
    if (!write) return 0x114;  // E_STREAMINVALID
    *status = 0;
    int error = TTGetEmbeddingType(dc, rights);
    if (error) return error;
    if (*rights == EMBED_NOEMBEDDING) return 0x104; // E_FONTNOTEMBEDDABLE
    if ((flags & SUBSET) && !characters && count) return 3; // E_CHARCODESETINVALID
    if (GetFontData(dc, TAG_OS2, 0, os2, sizeof os2) != sizeof os2) return 0x109; // E_NOOS2
    if (GetFontData(dc, TAG_HEAD, 0, head, sizeof head) != sizeof head) return E_NOTATRUETYPEFONT;
    u32 bytes = GetFontData(dc, 0, 0, 0, 0), root = info && info->size >= sizeof *info && info->root ? info->root_size & ~1u : 0;
    if (!bytes || bytes == 0xffffffffu) return 0xc; // E_ERRORACCESSINGFONTDATA
    u8 *data = malloc(bytes), *out = malloc(FIXED + NAMES * (NAME_MOST + 4) + 2 + root);
    if (!data || !out || GetFontData(dc, 0, 0, data, bytes) != bytes) error = data && out ? 0xc : 7; // E_NOFREEMEMORY
    if (!error && (flags & SUBSET) && count) {
        u8 *part = 0;
        u32 room, size;
        if (CreateFontPackage(data, bytes, &part, &room, &size, TTFCFP_FLAGS_SUBSET, 0, 0, language, 3, 1, characters, count, allocate, 0, release, 0))
            *status |= 4, flags &= ~(u32)SUBSET; // TTEMBED_SUBSETCANCEL, the whole font goes into the document
        else free(data), data = part, bytes = size;
    } else flags &= ~(u32)SUBSET;
    if (!error) {
        memset(out, 0, FIXED);
        put32(out + 4, bytes), put32(out + 8, 0x00020001);
        put32(out + 12, flags & (SUBSET | SCRAMBLED));
        memcpy(out + 16, os2 + 32, 10); // PANOSE
        out[26] = (u8)charset, out[27] = be16(os2 + 62) & 1;
        put32(out + 28, be16(os2 + 4)), put16(out + 32, be16(os2 + 8)), put16(out + 34, EOT_MAGIC);
        for (u32 i = 0; i < 4; ++i) put32(out + 36 + 4 * i, be32(os2 + 42 + 4 * i));
        for (u32 i = 0; i < 2; ++i) put32(out + 52 + 4 * i, be32(os2 + 78 + 4 * i));
        put32(out + 60, be32(head + 8));
        u32 at = FIXED + store_names(dc, out + FIXED);
        put16(out + at, root);
        if (root) memcpy(out + at + 2, info->root, root);
        at += 2 + root;
        put32(out, at + bytes);
        if (flags & SCRAMBLED) for (u32 i = 0; i < bytes; ++i) data[i] ^= SCRAMBLE;
        if (write(stream, out, at) != at || write(stream, data, bytes) != bytes) error = 0x108; // E_SAVETOSTREAMFAILED
    }
    if (data) free(data);
    if (out) free(out);
    return error;
}

static int fill(ReadStream read, void *stream, u8 *out, u32 bytes) {
    for (u32 got = 0, n; got < bytes; got += n) {
        n = read(stream, out + got, bytes - got);
        if (!n || n > bytes - got) return 0;
    }
    return 1;
}
EXPORT int TTLoadEmbeddedFont(Handle *font, u32 flags, u32 *rights, u32 wanted, u32 *status, ReadStream read, void *stream,
                              const u16 *family, const char *mac_family, const void *info) {
    (void)flags, (void)wanted, (void)info;
    u8 head[12];
    if (!font) return 8; // E_FONTREFERENCEINVALID
    *font = 0;
    if (!rights) return 0x116;
    if (!status) return 0x115;
    if (!read) return 0x114;
    *status = 0;
    if (family || mac_family) return 0x103; // E_NAMECHANGEFAILED, names stay as they are
    if (!fill(read, stream, head, sizeof head)) return 0x107; // E_READFROMSTREAMFAILED
    u32 total = le32(head), bytes = le32(head + 4), version = le32(head + 8);
    if ((version != 0x00010000 && version != 0x00020001 && version != 0x00020002) || total > 64u << 20 || total < FIXED || !bytes || bytes > total - FIXED)
        return 0x102; // E_FONTDATAINVALID
    u8 *all = malloc(total);
    if (!all) return 0x10a; // E_T2NOFREEMEMORY
    memcpy(all, head, sizeof head);
    int error = fill(read, stream, all + sizeof head, total - sizeof head) ? 0 : 0x107;
    if (!error && le16(all + 34) != EOT_MAGIC) error = 0x102;
    if (!error) {
        u32 kind = le32(all + 12), bits = le16(all + 32) & 14, count = 0;
        u8 *data = all + total - bytes; // The font ends the file.
        *rights = !bits ? EMBED_INSTALLABLE : bits & 8 ? EMBED_EDITABLE : bits & 4 ? EMBED_PREVIEWPRINT : EMBED_NOEMBEDDING;
        if (*rights == EMBED_NOEMBEDDING) error = 0x104;
        else if (kind & COMPRESSED) error = 0x111; // E_ERRORDECOMPRESSINGFONTDATA
        else {
            if (kind & SCRAMBLED) for (u32 i = 0; i < bytes; ++i) data[i] ^= SCRAMBLE;
            if (kind & SUBSET) *status |= 1; // TTLOAD_FONT_SUBSETTED
            *font = AddFontMemResourceEx(data, bytes, 0, &count);
            if (!*font) error = 0x110; // E_FONTINSTALLFAILED
        }
    }
    free(all);
    return error;
}
EXPORT int TTDeleteEmbeddedFont(Handle font, u32 flags, u32 *status) {
    if (flags) return 0x10c; // E_FLAGSINVALID
    if (!status) return 0x115;
    *status = 0;
    return font && RemoveFontMemResourceEx(font) ? E_NONE : 8;
}
