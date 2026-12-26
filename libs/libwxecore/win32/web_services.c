// SPDX-License-Identifier: MIT
// webservices.dll: Windows Web Services API. XML is read and written as text
// (UTF-8, input also UTF-16). The binary and MTOM encodings and listeners do
// not exist. Every operation completes before it returns, which the API
// allows: a caller only waits for its callback after WS_S_ASYNC.
#include "web_services.h"
// Interface parameters that have no effect here keep their documented names.
#pragma clang diagnostic ignored "-Wunused-parameter"
#pragma clang diagnostic ignored "-Wmissing-field-initializers"

static void *take(size_t n) { return HeapAlloc(GetProcessHeap(), 8, n ? n : 1); }
static void give(void *p) {
    if (p) HeapFree(GetProcessHeap(), 0, p);
}
static void copy(void *to, const void *from, size_t n) {
    if (n) __builtin_memcpy(to, from, n);
}
static int grow(void **p, u32 *cap, u32 need, u32 item) {
    if (need <= *cap) return 1;
    if (need > 0x7fffffffu / 2 / item) return 0;
    u32 n = *cap ? *cap : 16;
    while (n < need) n *= 2;
    void *next = take((size_t)n * item);
    if (!next) return 0;
    copy(next, *p, (size_t)*cap * item);
    give(*p);
    *p = next;
    *cap = n;
    return 1;
}

// Errors collect messages, the newest first.
struct WebError {
    Wide *strings;
    u32 count, cap, original;
    u16 language;
    struct Fault *fault;
    WebHeap *heap;
    Name action;
    XmlBuffer *header;
};
void WIN(WsFreeHeap, 4) WsFreeHeap(WebHeap *);
static void add_message(WebError *e, const u16 *s, u32 n) {
    u16 *text = take((size_t)n * 2 + 2);
    if (!text) return;
    if (!grow((void **)&e->strings, &e->cap, e->count + 1, sizeof(Wide))) {
        give(text);
        return;
    }
    copy(text, s, (size_t)n * 2);
    for (u32 j = e->count++; j; --j) e->strings[j] = e->strings[j - 1];
    e->strings[0] = (Wide){n, text};
}
static u32 fail(WebError *e, u32 hr, const char *text) {
    u16 wide[200];
    u32 n = 0;
    if (!e) return hr;
    for (; text[n] && n < COUNT(wide); ++n) wide[n] = (u8)text[n];
    add_message(e, wide, n);
    return hr;
}
static u32 no_memory(WebError *e) { return fail(e, WS_MEMORY, "Out of memory."); }
static u32 bad_argument(WebError *e) { return fail(e, WS_ARG, "An argument is not valid."); }

API(WsResetError, 4) WsResetError(WebError *e) {
    if (!e) return WS_ARG;
    for (u32 j = 0; j < e->count; ++j) give(e->strings[j].chars);
    e->count = e->original = 0;
    e->fault = NULL;
    e->header = NULL;
    e->action = (Name){0};
    WsFreeHeap(e->heap);
    e->heap = NULL;
    return 0;
}
API(WsCreateError, 12) WsCreateError(const Property *props, u32 count, WebError **out) {
    if (!out || (count && !props)) return WS_ARG;
    *out = NULL;
    u16 language = 0;
    for (u32 j = 0; j < count; ++j) {
        if (props[j].id != 2 || props[j].size != 2 || !props[j].value) return WS_ARG;
        language = *(u16 *)props[j].value;
    }
    WebError *e = take(sizeof *e);
    if (!e) return WS_MEMORY;
    e->language = language;
    *out = e;
    return 0;
}
void WIN(WsFreeError, 4) WsFreeError(WebError *e) {
    if (!e) return;
    WsResetError(e);
    give(e->strings);
    give(e);
}
API(WsGetErrorProperty, 16) WsGetErrorProperty(WebError *e, u32 id, void *out, u32 size) {
    if (!e || !out || size != (id == 2 ? 2 : 4)) return WS_ARG;
    if (id == 0) *(u32 *)out = e->count;
    else if (id == 1) *(u32 *)out = e->original;
    else if (id == 2) *(u16 *)out = e->language;
    else return WS_ARG;
    return 0;
}
API(WsSetErrorProperty, 16) WsSetErrorProperty(WebError *e, u32 id, const void *in, u32 size) {
    if (!e || !in || id != 1 || size != 4) return id == 0 || id == 2 ? WS_OPERATION : WS_ARG;
    e->original = *(const u32 *)in;
    return 0;
}
API(WsGetErrorString, 12) WsGetErrorString(WebError *e, u32 index, Wide *out) {
    if (!e || !out || index >= e->count) return WS_ARG;
    *out = e->strings[index];
    return 0;
}
API(WsAddErrorString, 8) WsAddErrorString(WebError *e, const Wide *s) {
    if (!e || !s || (s->length && !s->chars)) return WS_ARG;
    add_message(e, s->chars, s->length);
    return 0;
}

// A heap frees all of its blocks together.
typedef struct Chunk { struct Chunk *next; size_t size, used; u64 data[]; } Chunk;
struct WebHeap { Chunk *chunks; size_t max, trim, requested, actual; };
API(WsCreateHeap, 24) WsCreateHeap(size_t max, size_t trim, const Property *props, u32 count, WebHeap **out, WebError *e) {
    if (!out || (count && !props)) return bad_argument(e);
    *out = NULL;
    WebHeap *h = take(sizeof *h);
    if (!h) return no_memory(e);
    h->max = max;
    h->trim = trim;
    *out = h;
    return 0;
}
static u32 alloc(WebHeap *h, size_t size, void *out, WebError *e) {
    if (!h) return bad_argument(e);
    if (size > h->max || h->requested + size > h->max)
        return fail(e, WS_QUOTA, "The heap reached its maximum size.");
    size_t need = (size + 15) & ~(size_t)15;
    Chunk *c = h->chunks;
    if (!c || c->size - c->used < need) {
        size_t n = need > 4096 ? need : 4096;
        c = take(sizeof *c + 16 + n);
        if (!c) return no_memory(e);
        c->size = n;
        c->next = h->chunks;
        h->chunks = c;
        h->actual += n;
    }
    *(void **)out = (u8 *)(((uintptr_t)c->data + 15) & ~(uintptr_t)15) + c->used;
    c->used += need;
    h->requested += size;
    return 0;
}
API(WsAlloc, 16) WsAlloc(WebHeap *h, size_t size, void **out, WebError *e) { return out ? alloc(h, size, out, e) : bad_argument(e); }
API(WsResetHeap, 8) WsResetHeap(WebHeap *h, WebError *e) {
    if (!h) return bad_argument(e);
    for (Chunk *c = h->chunks, *next; c; c = next) {
        next = c->next;
        give(c);
    }
    h->chunks = NULL;
    h->requested = h->actual = 0;
    return 0;
}
void WIN(WsFreeHeap, 4) WsFreeHeap(WebHeap *h) {
    if (!h) return;
    WsResetHeap(h, NULL);
    give(h);
}
API(WsGetHeapProperty, 20) WsGetHeapProperty(WebHeap *h, u32 id, void *out, u32 size, WebError *e) {
    if (!h || !out || id > 3 || size != sizeof(size_t)) return bad_argument(e);
    const size_t v[] = {h->max, h->trim, h->requested, h->actual};
    *(size_t *)out = v[id];
    return 0;
}

static int bytes_equal(const u8 *a, const u8 *b, u32 n) {
    for (u32 j = 0; j < n; ++j)
        if (a[j] != b[j]) return 0;
    return 1;
}
static int same(const Name *a, const Name *b) {
    u32 n = a ? a->length : 0, m = b ? b->length : 0;
    return n == m && (!n || bytes_equal(a->bytes, b->bytes, n));
}
static int is(const Name *a, const char *text) {
    u32 n = 0;
    while (text[n]) ++n;
    return a->length == n && bytes_equal(a->bytes, (const u8 *)text, n);
}
#define NAME(text) ((Name){sizeof(text) - 1, (u8 *)(text), 0, 0})
API(WsXmlStringEquals, 12) WsXmlStringEquals(const Name *a, const Name *b, WebError *e) {
    return a && b ? !same(a, b) : bad_argument(e);
}
static u32 copy_name(WebHeap *h, const Name *from, Name *to, WebError *e) {
    *to = (Name){0};
    if (!from || !from->length) return 0;
    TRY(alloc(h, from->length, &to->bytes, e));
    copy(to->bytes, from->bytes, from->length);
    to->length = from->length;
    return 0;
}

// Text conversion. A negative count of a decoder marks invalid input.
static int decode8(const u8 *p, u32 n, u32 *cp) {
    if (!n) return -1;
    if (*p < 0x80) return *cp = *p, 1;
    int len = *p >= 0xf0 ? 4 : *p >= 0xe0 ? 3 : 2;
    if (*p < 0xc2 || *p > 0xf4 || n < (u32)len) return -1;
    u32 c = *p & (0x7f >> len);
    for (int j = 1; j < len; ++j) {
        if ((p[j] & 0xc0) != 0x80) return -1;
        c = c << 6 | (p[j] & 0x3f);
    }
    if ((len == 3 && c < 0x800) || (len == 4 && (c < 0x10000 || c > 0x10ffff)) || (c >= 0xd800 && c < 0xe000)) return -1;
    return *cp = c, len;
}
static u32 encode8(u32 c, u8 *out) {
    if (c < 0x80) return *out = c, 1;
    u32 len = c < 0x800 ? 2 : c < 0x10000 ? 3 : 4;
    for (u32 j = len; --j; c >>= 6) out[j] = 0x80 | (c & 0x3f);
    *out = (0xf00 >> len) | c;
    return len;
}
static int decode16(const u16 *p, u32 n, u32 *cp) {
    if (!n) return -1;
    if (*p < 0xd800 || *p >= 0xe000) return *cp = *p, 1;
    if (*p >= 0xdc00 || n < 2 || p[1] < 0xdc00 || p[1] >= 0xe000) return -1;
    return *cp = 0x10000 + ((*p - 0xd800u) << 10) + (p[1] - 0xdc00u), 2;
}
static u32 encode16(u32 c, u16 *out) {
    if (c < 0x10000) return *out = c, 1;
    out[0] = 0xd800 + ((c - 0x10000) >> 10);
    out[1] = 0xdc00 + (c & 0x3ff);
    return 2;
}
// Room for one more unit than counted, for a terminator.
static u32 widen(WebHeap *h, const u8 *p, u32 n, Wide *out, WebError *e) {
    u16 *w;
    u32 used = 0, cp;
    TRY(alloc(h, (size_t)n * 2 + 2, &w, e));
    for (u32 j = 0; j < n;) {
        int k = decode8(p + j, n - j, &cp);
        if (k < 0) return fail(e, WS_FORMAT, "The text is not valid UTF-8.");
        j += k;
        used += encode16(cp, w + used);
    }
    w[used] = 0;
    *out = (Wide){used, w};
    return 0;
}

// Dates count 100 ns since 0001-01-01.
#define FILETIME_BASE 504911232000000000ull
API(WsDateTimeToFileTime, 12) WsDateTimeToFileTime(const DateTime *in, u32 *out, WebError *e) {
    if (!in || !out) return bad_argument(e);
    if (in->ticks < FILETIME_BASE) return fail(e, WS_FORMAT, "The date is before 1601.");
    u64 t = in->ticks - FILETIME_BASE;
    out[0] = (u32)t;
    out[1] = t >> 32;
    return 0;
}
API(WsFileTimeToDateTime, 12) WsFileTimeToDateTime(const u32 *in, DateTime *out, WebError *e) {
    if (!in || !out) return bad_argument(e);
    u64 t = (u64)in[1] << 32 | in[0];
    if (t > 3155378975999999999ull - FILETIME_BASE) return fail(e, WS_FORMAT, "The date is after 9999.");
    *out = (DateTime){t + FILETIME_BASE, 0};
    return 0;
}

// An XML buffer is a serialized fragment that declares its own prefixes.
struct XmlBuffer { WebHeap *heap; u8 *data; u32 size; };
API(WsCreateXmlBuffer, 20) WsCreateXmlBuffer(WebHeap *h, const Property *props, u32 count, XmlBuffer **out, WebError *e) {
    if (!h || !out || (count && !props)) return bad_argument(e);
    TRY(alloc(h, sizeof **out, out, e));
    **out = (XmlBuffer){h, NULL, 0};
    return 0;
}

#include "web_reader.h"
#include "web_writer.h"
#include "web_types.h"
#include "web_soap.h"
