// SPDX-License-Identifier: MIT
// FindMimeFromData of urlmon.dll. Shared by PE32 and PE32+.
#include "dispatcher.h"
typedef uint8_t u8;
#ifdef _M_IX86
void *__stdcall CoTaskMemAlloc(uintptr_t);
#else
void *CoTaskMemAlloc(uintptr_t);
#endif
static u32 lower(u32 c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }

// The type of a document: its first bytes decide unless the server names a
// specific type, then the extension, then whether it reads as text.
typedef struct {
    u8 at, length;
    const char *bytes;
    const u16 *type;
} Signature;
static const Signature signatures[] = {
    {0, 5, "%PDF-", L"application/pdf"},
    {0, 8, "\x89PNG\r\n\x1a\n", L"image/x-png"},
    {0, 6, "GIF87a", L"image/gif"},
    {0, 6, "GIF89a", L"image/gif"},
    {0, 3, "\xff\xd8\xff", L"image/pjpeg"},
    {0, 2, "BM", L"image/bmp"},
    {0, 4, "II*\0", L"image/tiff"},
    {0, 4, "MM\0*", L"image/tiff"},
    {0, 4, "\xd7\xcd\xc6\x9a", L"image/x-wmf"},
    {40, 4, " EMF", L"image/x-emf"},
    {0, 5, "{\\rtf", L"text/richtext"},
    {0, 4, "%!PS", L"application/postscript"},
    {8, 4, "WAVE", L"audio/wav"},
    {8, 4, "AVI ", L"video/avi"},
    {0, 4, ".snd", L"audio/basic"},
    {0, 4, "PK\3\4", L"application/x-zip-compressed"},
    {0, 3, "\x1f\x8b\x08", L"application/x-gzip-compressed"},
    {0, 2, "MZ", L"application/x-msdownload"},
};
static const struct {
    const char *extension;
    const u16 *type;
} extensions[] = {
    {"htm", L"text/html"}, {"html", L"text/html"}, {"txt", L"text/plain"}, {"css", L"text/css"},
    {"xml", L"text/xml"}, {"js", L"application/javascript"}, {"json", L"application/json"},
    {"svg", L"image/svg+xml"}, {"png", L"image/x-png"}, {"gif", L"image/gif"}, {"jpg", L"image/pjpeg"},
    {"jpeg", L"image/pjpeg"}, {"bmp", L"image/bmp"}, {"tif", L"image/tiff"}, {"tiff", L"image/tiff"},
    {"ico", L"image/x-icon"}, {"pdf", L"application/pdf"}, {"rtf", L"text/richtext"},
    {"zip", L"application/x-zip-compressed"}, {"wav", L"audio/wav"}, {"mp3", L"audio/mpeg"},
    {"mp4", L"video/mp4"}, {"avi", L"video/avi"}, {"exe", L"application/x-msdownload"},
    {"dll", L"application/x-msdownload"},
};
static const u16 *type_of_name(const u16 *url) {
    const u16 *dot = NULL;
    u32 n = 0;
    for (; url[n] && url[n] != '?' && url[n] != '#'; ++n) {
        if (url[n] == '.') dot = url + n + 1;
        if (url[n] == '/' || url[n] == '\\') dot = NULL;
    }
    for (u32 i = 0; dot && i < sizeof extensions / sizeof *extensions; ++i) {
        const char *e = extensions[i].extension;
        u32 k = 0;
        while (e[k] && dot + k < url + n && lower(dot[k]) == (u8)e[k]) ++k;
        if (!e[k] && dot + k == url + n) return extensions[i].type;
    }
    return NULL;
}
static int is_name(const u16 *a, const u16 *b) {
    while (*b && lower(*a) == *b) ++a, ++b;
    return !*b && (!*a || *a == ';' || *a == ' ');
}
static int looks_like_page(const u8 *p, u32 n) {
    static const char *const tags[] = {"<!doctype html", "<html", "<head", "<body", "<title", "<script"};
    u32 at = 0;
    if (n >= 3 && p[0] == 0xef && p[1] == 0xbb && p[2] == 0xbf) at = 3;
    while (at < n && (p[at] == ' ' || (p[at] >= 9 && p[at] <= 13))) ++at;
    for (u32 t = 0; t < sizeof tags / sizeof *tags; ++t) {
        u32 k = 0;
        while (tags[t][k] && at + k < n && lower(p[at + k]) == (u8)tags[t][k]) ++k;
        if (!tags[t][k]) return 1;
    }
    return 0;
}
u32 WIN(FindMimeFromData, 32) FindMimeFromData(void *context, const u16 *url, const void *data, u32 bytes,
                                                       const u16 *proposed, u32 flags, u16 **out, u32 reserved) {
    (void)context, (void)flags;
    if (!out || reserved || (!url && !data)) return 0x80070057;
    *out = NULL;
    const u16 *type = NULL;
    const u8 *p = data;
    u32 n = !p ? 0 : bytes > 256 ? 256 : bytes;
    // A type that does not merely say "unknown" is kept.
    if (proposed && *proposed && !is_name(proposed, L"text/plain") &&
        !is_name(proposed, L"application/octet-stream"))
        type = proposed;
    for (u32 i = 0; !type && i < sizeof signatures / sizeof *signatures; ++i) {
        const Signature *s = signatures + i;
        if (n >= (u32)s->at + s->length && !__builtin_memcmp(p + s->at, s->bytes, s->length)) type = s->type;
    }
    if (!type && looks_like_page(p, n)) type = L"text/html";
    if (!type && url) type = type_of_name(url);
    if (!type) type = proposed && *proposed ? proposed : NULL;
    if (!type) {
        if (!n) return (u32)0x80070002; // neither a known name nor content
        type = L"text/plain";
        for (u32 i = 0; i < n; ++i)
            if (p[i] < 9 || (p[i] > 13 && p[i] < 32 && p[i] != 27)) type = L"application/octet-stream";
    }
    u32 length = 0;
    while (type[length++]) {}
    if (!(*out = CoTaskMemAlloc(length * sizeof(u16)))) return 0x8007000e; // E_OUTOFMEMORY
    __builtin_memcpy(*out, type, length * sizeof(u16));
    return 0;
}
