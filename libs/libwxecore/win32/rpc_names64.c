// SPDX-License-Identifier: MIT
// PE32+: comparing identifiers and taking binding texts apart. A text is
// "object@protocol:address[endpoint,options]".
#include "calls64.h"
enum { BAD_ARG = 87, BAD_BINDING_TEXT = 1700, BAD_BINDING = 1702, NO_PROTOCOL = 1703, BAD_PROTOCOL = 1704, OOM = 14 };
void *wxe_rpc_alloc(size_t);
u32 RpcStringFreeW(u16 **);
void *CoTaskMemAlloc(size_t);
void CoTaskMemFree(void *);

EXPORT int UuidCompare(const void *a, const void *b, u32 *status) {
    static const u8 nil[16];
    const u8 *x = a ? a : nil, *y = b ? b : nil;
    if (status) *status = 0;
    // The first three fields are numbers with the low byte first.
    static const u8 order[16] = {3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15};
    for (u32 i = 0; i < 16; ++i)
        if (x[order[i]] != y[order[i]]) return x[order[i]] < y[order[i]] ? -1 : 1;
    return 0;
}
EXPORT int UuidEqual(const void *a, const void *b, u32 *status) { return !UuidCompare(a, b, status); }
EXPORT int UuidIsNil(const void *a, u32 *status) { return !UuidCompare(a, NULL, status); }
EXPORT void *NdrOleAllocate(size_t size) { return CoTaskMemAlloc(size); }
EXPORT void NdrOleFree(void *p) { CoTaskMemFree(p); }
// Waiting for the other side has no limit of its own, so the wish is only checked.
EXPORT u32 RpcMgmtSetComTimeout(Handle binding, u32 limit) { return !binding ? BAD_BINDING : limit > 10 ? BAD_ARG : 0; }

static int same(const u16 *a, const char *b) {
    while (*b && *a == (u8)*b) ++a, ++b;
    return *a == (u8)*b;
}
// Only calls on this computer are offered.
EXPORT u32 RpcNetworkIsProtseqValidW(const u16 *protocol) {
    static const char *const known[] = {"ncacn_ip_tcp", "ncacn_np", "ncacn_http", "ncadg_ip_udp"};
    if (!protocol) return BAD_PROTOCOL;
    if (same(protocol, "ncalrpc")) return 0;
    for (u32 i = 0; i < sizeof known / sizeof *known; ++i) if (same(protocol, known[i])) return NO_PROTOCOL;
    return BAD_PROTOCOL;
}

typedef struct { const u16 *at; u32 count; } Part;
// Moves behind `stop`. A backslash takes the meaning from the next sign.
static int part(const u16 **at, const u16 *end, u16 stop, Part *out) {
    for (const u16 *p = *at; p < end; ++p) {
        if (*p == '\\' && p + 1 < end) ++p;
        else if (*p == stop) return *out = (Part){*at, (u32)(p - *at)}, *at = p + 1, 1;
    }
    return 0;
}
static u32 copy(Part part, u16 **out) {
    if (!out) return 0;
    u16 *text = wxe_rpc_alloc(((size_t)part.count + 1) * sizeof *text);
    if (!text) return OOM;
    u32 n = 0;
    for (u32 i = 0; i < part.count; ++i) {
        if (part.at[i] == '\\' && i + 1 < part.count) ++i;
        text[n++] = part.at[i];
    }
    text[n] = 0;
    *out = text;
    return 0;
}
EXPORT u32 RpcStringBindingParseW(const u16 *text, u16 **object, u16 **protocol, u16 **address, u16 **endpoint, u16 **options) {
    u16 **const out[5] = {object, protocol, address, endpoint, options};
    for (u32 i = 0; i < 5; ++i) if (out[i]) *out[i] = NULL;
    if (!text) return BAD_BINDING_TEXT;
    const u16 *end = text;
    while (*end) ++end;
    Part parts[5] = {{end, 0}, {end, 0}, {end, 0}, {end, 0}, {end, 0}};
    part(&text, end, '@', &parts[0]);
    if (!part(&text, end, ':', &parts[1]) || !parts[1].count) return BAD_BINDING_TEXT;
    if (part(&text, end, '[', &parts[2])) {
        Part inside;
        if (!part(&text, end, ']', &inside) || text != end) return BAD_BINDING_TEXT;
        const u16 *at = inside.at, *stop = at + inside.count;
        if (part(&at, stop, ',', &parts[3])) {
            parts[4] = (Part){at, (u32)(stop - at)};
        } else {
            parts[3] = inside;
        }
        static const char word[] = "endpoint="; // the endpoint may carry its name
        u32 n = 0;
        while (n < 9 && n < parts[3].count && parts[3].at[n] == (u8)word[n]) ++n;
        if (n == 9) parts[3].at += 9, parts[3].count -= 9;
    } else {
        parts[2] = (Part){text, (u32)(end - text)};
    }
    u32 error = 0;
    for (u32 i = 0; i < 5 && !error; ++i) error = copy(parts[i], out[i]);
    if (error) for (u32 i = 0; i < 5; ++i) if (out[i]) RpcStringFreeW(out[i]);
    return error;
}
