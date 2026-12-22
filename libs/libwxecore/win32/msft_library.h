// SPDX-License-Identifier: MIT
// Read only the metadata needed to identify and publish a Win32 MSFT
// library. File-supplied type descriptors never provide callable slots.
#pragma once

typedef struct {
    Guid id;
    u32 locale, system;
    u16 major, minor, flags, reserved;
} LibraryAttr;
_Static_assert(sizeof(LibraryAttr) == 32, "PE32 TLIBATTR");

typedef struct {
    LibraryAttr attr;
    u32 count;
    u16 name[256], description[512];
    u8 kinds[4096];
} MsftMetadata;

static u32 msft_u32(const u8 *p) {
    u32 v;
    __builtin_memcpy(&v, p, 4);
    return v;
}

typedef struct { const u8 *data; u32 bytes; } MsftSegment;
static int msft_name(MsftSegment names, u32 at, u16 *out) {
    if (at % 4 || at > names.bytes || names.bytes - at < 12) return 0;
    const u8 *p = names.data + at;
    unsigned n = p[8];
    if (!n || n > names.bytes - at - 12) return 0;
    if (out) {
        for (unsigned i = 0; i < n; ++i) {
            if (p[12 + i] < 32) return 0;
            out[i] = p[12 + i];
        }
        out[n] = 0;
    }
    return 1;
}

static int msft_metadata(const u8 *data, u32 bytes, MsftMetadata *out) {
    if (bytes < 84 || bytes > 16 * 1024 * 1024 ||
        msft_u32(data) != 0x5446534d || msft_u32(data + 4) != 0x10002) return 0;
    u32 format = msft_u32(data + 20), count = msft_u32(data + 32);
    if ((format & 15) != 1 || !count || count > sizeof out->kinds) return 0;
    u32 index = 84 + ((format & 0x100) ? 4 : 0);
    u32 directory = index + 4 * count, end = directory + 15 * 16;
    if (end > bytes) return 0;
    MsftSegment seg[15] = {0};
    for (unsigned i = 0; i < 15; ++i) {
        const u8 *p = data + directory + 16 * i;
        u32 start = msft_u32(p), size = msft_u32(p + 4);
        if (!size) continue;
        if (start % 4 || start < end || start > bytes || size > bytes - start) return 0;
        for (unsigned j = 0; j < i; ++j)
            if (seg[j].bytes && data + start < seg[j].data + seg[j].bytes &&
                seg[j].data < data + start + size) return 0;
        seg[i] = (MsftSegment){data + start, size};
    }
    u32 guid = msft_u32(data + 8);
    if (seg[0].bytes != count * 100 || seg[5].bytes % 24 || seg[9].bytes % 8 ||
        guid % 24 || guid >= seg[5].bytes ||
        !msft_name(seg[7], msft_u32(data + 56), out->name)) return 0;
    u8 seen[512] = {0};
    for (u32 i = 0; i < count; ++i) {
        u32 off = msft_u32(data + index + 4 * i), item = off / 100;
        if (off % 100 || item >= count || (seen[item / 8] & (1u << (item % 8)))) return 0;
        seen[item / 8] |= 1u << (item % 8);
        const u8 *ty = seg[0].data + off;
        u32 id = msft_u32(ty + 44);
        if ((ty[0] & 15) > 7 || (id != UINT32_MAX && (id % 24 || id >= seg[5].bytes)) ||
            !msft_name(seg[7], msft_u32(ty + 52), NULL)) return 0;
        out->kinds[i] = ty[0] & 15;
    }
    out->description[0] = 0;
    u32 help = msft_u32(data + 36);
    if (help != UINT32_MAX) {
        if (help > seg[8].bytes || seg[8].bytes - help < 2) return 0;
        const u8 *s = seg[8].data + help;
        unsigned n = s[0] | (s[1] << 8);
        if (n > seg[8].bytes - help - 2 || n >= 512) return 0;
        for (unsigned i = 0; i < n; ++i) out->description[i] = s[i + 2];
        out->description[n] = 0;
    }
    u32 version = msft_u32(data + 24);
    // The second LCID is the library locale. The first is for string decoding.
    out->attr = (LibraryAttr){.locale=msft_u32(data + 16), .system=1,
        .major=(u16)version, .minor=(u16)(version >> 16), .flags=(u16)msft_u32(data + 28)};
    __builtin_memcpy(&out->attr.id, seg[5].data + guid, 16);
    out->count = count;
    const Guid zero = {0};
    return __builtin_memcmp(&out->attr.id, &zero, 16) != 0;
}
