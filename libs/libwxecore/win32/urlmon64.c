// SPDX-License-Identifier: MIT
// URL helpers of PE32+ urlmon.dll: options of the session, types of files,
// parts of addresses, and the ownership of bind data. Nothing here opens a
// connection.
#include "dispatcher.h"
#define EXPORT __declspec(dllexport)
typedef uint8_t u8;
enum {
    FAILED = 1, // S_FALSE
    BAD_ARG = (int)0x80070057,
    BAD_POINTER = (int)0x80004003,
    NO_MEMORY = (int)0x8007000e,
    NOT_HERE = (int)0x80004001,
    NO_INTERFACE = (int)0x80004002,
    DEFAULT_ACTION = (int)0x800c0011, // INET_E_DEFAULT_ACTION
};
void *CoTaskMemAlloc(uintptr_t);
void CoTaskMemFree(void *);
void *GlobalAlloc(u32, uintptr_t);
uintptr_t GlobalSize(const void *);
void *GlobalLock(void *);
int GlobalUnlock(void *);
uintptr_t CopyImage(uintptr_t, u32, int, int, u32);
u32 UrlCanonicalizeW(const u16 *, u16 *, u32 *, u32);
u32 UrlEscapeW(const u16 *, u16 *, u32 *, u32);
u32 UrlUnescapeW(u16 *, u16 *, u32 *, u32);
u32 UrlGetPartW(const u16 *, u16 *, u32 *, u32, u32);
u32 PathCreateFromUrlW(const u16 *, u16 *, u32 *, u32);
u32 UrlCreateFromPathW(const u16 *, u16 *, u32 *, u32);
u32 CreateURLMoniker(void *, const u16 *, void **);

#define METHOD(object, index, type) ((type)(*(void *const *const *)(object))[index])
static void retain(void *object) {
    if (object) METHOD(object, 1, u32 (*)(void *))(object);
}
static void drop(void *object) {
    if (object) METHOD(object, 2, u32 (*)(void *))(object);
}
static u32 length(const u16 *s) {
    u32 n = 0;
    while (s[n]) ++n;
    return n;
}
static u16 fold(u16 c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
static u16 *duplicate(const u16 *s) {
    uintptr_t bytes = 2 * ((uintptr_t)length(s) + 1);
    u16 *out = CoTaskMemAlloc(bytes);
    if (out) __builtin_memcpy(out, s, bytes);
    return out;
}

// Options of the process. Only the name sent to servers has a value here;
// the connection options belong to WinINet and are accepted without effect.
enum { OPTION_AGENT = 0x10000001, OPTION_AGENT_REFRESH, AGENT_LIMIT = 512 };
static const char default_agent[] =
    "Mozilla/4.0 (compatible; MSIE 7.0; Windows NT 10.0; Win64; x64; Trident/7.0)";
static char agent[AGENT_LIMIT];
static u8 agent_busy;
static void agent_lock(void) {
    while (__atomic_test_and_set(&agent_busy, __ATOMIC_ACQUIRE)) __asm__ volatile("pause");
}
static void agent_unlock(void) { __atomic_clear(&agent_busy, __ATOMIC_RELEASE); }

EXPORT u32 UrlMkSetSessionOption(u32 option, const void *value, u32 bytes, u32 reserved) {
    if (reserved) return BAD_ARG;
    if (option == OPTION_AGENT) {
        const char *s = value;
        if (!s || !bytes) return BAD_ARG;
        u32 n = 0;
        while (n < bytes && s[n]) ++n;
        if (n >= AGENT_LIMIT) return BAD_ARG;
        agent_lock();
        __builtin_memcpy(agent, s, n);
        agent[n] = 0;
        agent_unlock();
        return 0;
    }
    if (option == OPTION_AGENT_REFRESH) {
        agent_lock();
        agent[0] = 0;
        agent_unlock();
        return 0;
    }
    // INTERNET_OPTION_REFRESH and INTERNET_OPTION_PROXY.
    return option == 37 || option == 38 ? 0 : BAD_ARG;
}
EXPORT u32 UrlMkGetSessionOption(u32 option, void *value, u32 bytes, u32 *used, u32 reserved) {
    if (reserved || !used || option != OPTION_AGENT) return BAD_ARG;
    agent_lock();
    const char *s = agent[0] ? agent : default_agent;
    u32 n = 0;
    while (s[n++]) {}
    *used = n;
    int fits = value && n <= bytes;
    if (fits) __builtin_memcpy(value, s, n);
    agent_unlock();
    return fits ? 0 : NO_MEMORY;
}
EXPORT u32 ObtainUserAgentString(u32 option, char *out, u32 *size) {
    if (option > 7 || !size) return BAD_ARG;
    u32 capacity = out ? *size : 0;
    *size = sizeof default_agent;
    if (capacity < sizeof default_agent) return NO_MEMORY;
    __builtin_memcpy(out, default_agent, sizeof default_agent);
    return 0;
}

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
        while (e[k] && dot + k < url + n && fold(dot[k]) == (u8)e[k]) ++k;
        if (!e[k] && dot + k == url + n) return extensions[i].type;
    }
    return NULL;
}
static int is_name(const u16 *a, const u16 *b) {
    while (*b && fold(*a) == *b) ++a, ++b;
    return !*b && (!*a || *a == ';' || *a == ' ');
}
static int looks_like_page(const u8 *p, u32 n) {
    static const char *const tags[] = {"<!doctype html", "<html", "<head", "<body", "<title", "<script"};
    u32 at = 0;
    if (n >= 3 && p[0] == 0xef && p[1] == 0xbb && p[2] == 0xbf) at = 3;
    while (at < n && (p[at] == ' ' || (p[at] >= 9 && p[at] <= 13))) ++at;
    for (u32 t = 0; t < sizeof tags / sizeof *tags; ++t) {
        u32 k = 0;
        while (tags[t][k] && at + k < n && fold(p[at + k]) == (u8)tags[t][k]) ++k;
        if (!tags[t][k]) return 1;
    }
    return 0;
}
EXPORT u32 FindMimeFromData(void *context, const u16 *url, const void *data, u32 bytes, const u16 *proposed,
                            u32 flags, u16 **out, u32 reserved) {
    (void)context, (void)flags;
    if (!out || reserved || (!url && !data)) return BAD_ARG;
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
    *out = duplicate(type);
    return *out ? 0 : NO_MEMORY;
}

typedef struct {
    u32 kind;
    void *value;
    void *owner;
} Medium;
void ReleaseStgMedium(Medium *);
// An owner keeps the content alive, so the copy shares it.
EXPORT u32 CopyStgMedium(const Medium *from, Medium *to) {
    enum { NONE, MEMORY, FILE, STREAM = 4, STORAGE = 8, GDI = 16 };
    if (!from || !to) return BAD_POINTER;
    Medium m = *from;
    if (m.kind == STREAM || m.kind == STORAGE) {
        retain(m.value);
    } else if (m.kind == FILE) {
        if (m.value && !(m.value = duplicate(m.value))) return NO_MEMORY;
    } else if (m.owner || !m.value || m.kind == NONE) {
        // Nothing to copy.
    } else if (m.kind == MEMORY) {
        uintptr_t n = GlobalSize(m.value);
        void *copy = GlobalAlloc(2, n), *source = GlobalLock(m.value), *target = copy ? GlobalLock(copy) : NULL;
        if (source && target) __builtin_memcpy(target, source, n);
        if (source) GlobalUnlock(m.value);
        if (target) GlobalUnlock(copy);
        if (!source || !target) return NO_MEMORY;
        m.value = copy;
    } else if (m.kind == GDI) {
        m.value = (void *)CopyImage((uintptr_t)m.value, 0, 0, 0, 0);
        if (!m.value) return NO_MEMORY;
    } else {
        return NOT_HERE; // metafiles
    }
    retain(m.owner);
    *to = m;
    return 0;
}

typedef struct {
    u32 size;
    u16 *extra;
    Medium data;
    u32 flags, verb;
    u16 *custom_verb;
    u32 data_bytes, options, option_flags, code_page;
    struct { u32 size; void *descriptor; int inherit; } security;
    u8 interface_id[16];
    void *object;
    u32 reserved;
} BindInfo;
_Static_assert(sizeof(BindInfo) == 128, "BINDINFO");
EXPORT void ReleaseBindInfo(BindInfo *info) {
    if (!info || info->size < 64) return;
    u32 size = info->size;
    CoTaskMemFree(info->extra);
    CoTaskMemFree(info->custom_verb);
    ReleaseStgMedium(&info->data);
    if (size >= __builtin_offsetof(BindInfo, reserved)) drop(info->object);
    __builtin_memset(info, 0, size < sizeof *info ? size : sizeof *info);
    info->size = size;
}

EXPORT u32 CreateURLMonikerEx(void *base, const u16 *url, void **out, u32 flags) {
    if (flags > 2) return BAD_ARG;
    return CreateURLMoniker(base, url, out);
}

// The callback travels with the bind context.
typedef u32 (*Register)(void *, const u16 *, void *);
typedef u32 (*Lookup)(void *, const u16 *, void **);
typedef u32 (*Remove)(void *, const u16 *);
#define CALLBACK_KEY L"_BSCB_Holder_"
EXPORT u32 RegisterBindStatusCallback(void *context, void *callback, void **previous, u32 reserved) {
    if (!context || !callback || reserved) return BAD_ARG;
    void *old = NULL;
    METHOD(context, 10, Lookup)(context, CALLBACK_KEY, &old);
    u32 hr = METHOD(context, 9, Register)(context, CALLBACK_KEY, callback);
    if (previous) *previous = (int)hr >= 0 ? old : NULL;
    if (!previous || (int)hr < 0) drop(old);
    return hr;
}
EXPORT u32 RevokeBindStatusCallback(void *context, void *callback) {
    if (!context || !callback) return BAD_ARG;
    void *old = NULL;
    METHOD(context, 10, Lookup)(context, CALLBACK_KEY, &old);
    if (old == callback) METHOD(context, 12, Remove)(context, CALLBACK_KEY);
    drop(old);
    return 0;
}

static u32 deliver(const u16 *s, u32 n, u16 *out, u32 capacity, u32 *used) {
    if (used) *used = n + (n >= capacity);
    if (n >= capacity || !out) return (u32)0x80004003; // E_POINTER: too small
    __builtin_memcpy(out, s, 2 * n);
    out[n] = 0;
    return 0;
}
// Protocols the program answers itself (IInternetSession::RegisterNameSpace),
// the newest first. An entry holds a reference to its class factory.
typedef struct Space {
    struct Space *next;
    void *factory;
    u16 *protocol;
} Space;
static Space *spaces;
static u8 spaces_busy;
static void spaces_lock(void) {
    while (__atomic_test_and_set(&spaces_busy, __ATOMIC_ACQUIRE)) __asm__ volatile("pause");
}
static void spaces_unlock(void) { __atomic_clear(&spaces_busy, __ATOMIC_RELEASE); }
// The name of `space` is `s` up to its end, or up to the colon in an address.
static int names(const Space *space, const u16 *s, u16 end) {
    const u16 *name = space->protocol;
    while (*name && fold(*name) == fold(*s)) ++name, ++s;
    return !*name && *s == end;
}
// The factory that answers for `url`, with a reference for the caller.
static void *factory_for(const u16 *url) {
    void *factory = NULL;
    spaces_lock();
    for (Space *s = spaces; s && !factory; s = s->next)
        if (names(s, url, ':')) retain(factory = s->factory);
    spaces_unlock();
    return factory;
}
typedef u32 (*Query)(void *, const u8 *, void **);
typedef u32 (*Create)(void *, void *, const u8 *, void **);
#define INTERNET_ID(first) {first, 0xc9, 0xea, 0x79, 0xf9, 0xba, 0xce, 0x11, 0x8c, 0x82, 0, 0xaa, 0, 0x4b, 0xa9, 0x0b}
// The factory itself or an object of it may explain addresses.
static void *information_for(const u16 *url) {
    static const u8 id[16] = INTERNET_ID(0xec); // IInternetProtocolInfo
    void *factory = factory_for(url), *info = NULL;
    if (!factory) return NULL;
    if ((int)METHOD(factory, 0, Query)(factory, id, &info) < 0) {
        info = NULL;
        if ((int)METHOD(factory, 3, Create)(factory, NULL, id, &info) < 0) info = NULL;
    }
    drop(factory);
    return info;
}

EXPORT u32 CoInternetParseUrl(const u16 *url, u32 action, u32 flags, u16 *out, u32 capacity, u32 *used,
                              u32 reserved) {
    enum { CANONICAL = 1, FRIENDLY, SECURITY, ROOT, DOCUMENT, ANCHOR, ENCODE, DECODE, PATH, FROM_PATH, MIME,
           SERVER, SCHEMA, SITE, DOMAIN, LOCATION, SECURITY_DOMAIN };
    if (!url || !out || reserved) return BAD_ARG;
    u32 n = capacity, hr;
    void *info = information_for(url);
    if (info) {
        hr = METHOD(info, 3, u32 (*)(void *, const u16 *, u32, u32, u16 *, u32, u32 *, u32))(
            info, url, action, flags, out, capacity, used ? used : &n, 0);
        drop(info);
        if ((int)hr >= 0) return hr;
        n = capacity;
    }
    u32 end = length(url), mark = end;
    for (u32 i = 0; i < end && mark == end; ++i)
        if (url[i] == '#') mark = i;
    switch (action) {
    case CANONICAL: hr = UrlCanonicalizeW(url, out, &n, flags); break;
    case ENCODE: hr = UrlUnescapeW((u16 *)url, out, &n, flags); break; // named the wrong way round
    case DECODE: hr = UrlEscapeW(url, out, &n, flags); break;
    case PATH: hr = PathCreateFromUrlW(url, out, &n, 0); break;
    case FROM_PATH: hr = UrlCreateFromPathW(url, out, &n, 0); break;
    case SCHEMA: hr = UrlGetPartW(url, out, &n, 1, 0); break;
    case DOMAIN:
    case SITE: hr = UrlGetPartW(url, out, &n, 2, 0); break;
    case SECURITY:
    case SECURITY_DOMAIN:
    case FRIENDLY: return deliver(url, end, out, capacity, used);
    case DOCUMENT: return deliver(url, mark, out, capacity, used);
    case LOCATION:
    case ANCHOR: return deliver(url + mark, end - mark, out, capacity, used);
    case ROOT: {
        u32 at = 0;
        while (at < end && url[at] != ':') ++at;
        if (at + 2 >= end || url[at + 1] != '/' || url[at + 2] != '/') return BAD_ARG;
        for (at += 3; at < end && url[at] != '/' && url[at] != '?' && url[at] != '#';) ++at;
        return deliver(url, at, out, capacity, used);
    }
    default: return action == MIME || action == SERVER ? (u32)NOT_HERE : DEFAULT_ACTION;
    }
    if (used) *used = n;
    return hr;
}

EXPORT u32 CoInternetCompareUrl(const u16 *a, const u16 *b, u32 flags) {
    if (!a || !b) return BAD_ARG;
    void *info = information_for(a);
    if (info) {
        u32 hr = METHOD(info, 5, u32 (*)(void *, const u16 *, const u16 *, u32))(info, a, b, flags);
        drop(info);
        if ((int)hr >= 0) return hr;
    }
    enum { LIMIT = 2084 };
    u16 *text = CoTaskMemAlloc(4 * LIMIT);
    if (!text) return NO_MEMORY;
    u32 n = LIMIT, m = LIMIT, same = 0;
    if (!UrlCanonicalizeW(a, text, &n, 0) && !UrlCanonicalizeW(b, text + LIMIT, &m, 0)) {
        if (flags && n && text[n - 1] == '/') --n;
        if (flags && m && text[LIMIT + m - 1] == '/') --m;
        same = n == m && !__builtin_memcmp(text, text + LIMIT, 2 * n);
    }
    CoTaskMemFree(text);
    return same ? 0 : FAILED;
}

EXPORT u32 CoInternetQueryInfo(const u16 *url, u32 option, u32 flags, void *out, u32 bytes, u32 *used,
                               u32 reserved) {
    enum { NAVIGABLE = 7, NETWORK, CACHED, CACHED_ENTRY, CACHED_OR_MAPPED, USES_CACHE, SECURE, SAFE, HISTORY };
    (void)flags;
    if (!url || !out || reserved) return BAD_ARG;
    u32 count = 0;
    void *info = information_for(url);
    if (info) {
        u32 hr = METHOD(info, 6, u32 (*)(void *, const u16 *, u32, u32, void *, u32, u32 *, u32))(
            info, url, option, flags, out, bytes, used ? used : &count, 0);
        drop(info);
        if ((int)hr >= 0) return hr;
    }
    if (option < NAVIGABLE || option > HISTORY) return DEFAULT_ACTION;
    if (used) *used = 4;
    if (bytes < 4) return FAILED;
    u32 n = 0, web = 1;
    while (n < 4 && fold(url[n]) == (u8)"http"[n]) ++n;
    if (n < 4) web = 0;
    int encrypted = web && fold(url[4]) == 's' && url[5] == ':';
    if (web && !encrypted && url[4] != ':') web = 0;
    *(u32 *)out = option == NETWORK || option == USES_CACHE ? web : option == SECURE ? (u32)encrypted
                : option == NAVIGABLE;
    return 0;
}

// The session of the process. MIME filters are refused: nothing here would
// ask them.
typedef struct { const void *const *methods; } Session;
static u32 session_query(Session *s, const u8 *id, void **out) {
    static const u8 unknown[16] = {[8] = 0xc0, [15] = 0x46};
    static const u8 session[16] = {0xe7, 0xc9, 0xea, 0x79, 0xf9, 0xba, 0xce, 0x11,
                                   0x8c, 0x82, 0, 0xaa, 0, 0x4b, 0xa9, 0x0b};
    if (!out) return BAD_POINTER;
    int known = id && (!__builtin_memcmp(id, unknown, 16) || !__builtin_memcmp(id, session, 16));
    *out = known ? s : NULL;
    return known ? 0 : NO_INTERFACE;
}
static u32 session_reference(Session *s) { return (void)s, 1; }
static u32 register_space(Session *s, void *factory, const u8 *id, const u16 *protocol, u32 count,
                          const u16 *const *patterns, u32 reserved) {
    (void)s, (void)id, (void)count, (void)patterns, (void)reserved;
    if (!factory || !protocol) return BAD_POINTER;
    Space *space = CoTaskMemAlloc(sizeof *space);
    u16 *name = space ? duplicate(protocol) : NULL;
    if (!name) {
        CoTaskMemFree(space);
        return NO_MEMORY;
    }
    retain(factory);
    space->factory = factory;
    space->protocol = name;
    spaces_lock();
    space->next = spaces;
    spaces = space;
    spaces_unlock();
    return 0;
}
static u32 unregister_space(Session *s, void *factory, const u16 *protocol) {
    (void)s;
    if (!factory || !protocol) return BAD_POINTER;
    Space *found = NULL;
    spaces_lock();
    for (Space **at = &spaces; *at; at = &(*at)->next)
        if ((*at)->factory == factory && names(*at, protocol, 0)) {
            found = *at;
            *at = found->next;
            break;
        }
    spaces_unlock();
    if (found) {
        drop(found->factory);
        CoTaskMemFree(found->protocol);
        CoTaskMemFree(found);
    }
    return 0;
}
static u32 unregister_filter(Session *s, void *factory, const u16 *type) {
    return (void)s, (void)factory, (void)type, 0;
}
static u32 register_filter(Session *s, void *factory, const u8 *id, const u16 *type) {
    (void)s, (void)id;
    return factory && type ? NOT_HERE : BAD_ARG;
}
// Only protocols of the program can be bound; the built-in ones have no
// protocol object here.
static u32 create_binding(Session *s, void *context, const u16 *url, void *outer, void **object, void **protocol,
                          u32 options) {
    static const u8 unknown[16] = {[8] = 0xc0, [15] = 0x46}, id[16] = INTERNET_ID(0xe4); // IInternetProtocol
    (void)s, (void)context, (void)options;
    if (object) *object = NULL;
    if (!url || !protocol) return BAD_ARG;
    *protocol = NULL;
    if (outer && !object) return BAD_ARG;
    void *factory = factory_for(url), *made = NULL;
    if (!factory) return NOT_HERE;
    u32 hr = METHOD(factory, 3, Create)(factory, outer, outer ? unknown : id, &made);
    drop(factory);
    if ((int)hr < 0) return hr;
    if (!outer) {
        *protocol = made;
        return hr;
    }
    hr = METHOD(made, 0, Query)(made, id, protocol);
    if ((int)hr < 0) drop(made);
    else *object = made;
    return hr;
}
static u32 session_set(Session *s, u32 option, void *value, u32 bytes, u32 reserved) {
    return (void)s, UrlMkSetSessionOption(option, value, bytes, reserved);
}
static u32 session_get(Session *s, u32 option, void *value, u32 *bytes, u32 reserved) {
    (void)s;
    return bytes ? UrlMkGetSessionOption(option, value, *bytes, bytes, reserved) : (u32)BAD_ARG;
}
EXPORT u32 CoInternetGetSession(u32 mode, Session **out, u32 reserved) {
    static const void *const methods[] = {session_query, session_reference, session_reference, register_space,
                                          unregister_space, register_filter, unregister_filter, create_binding,
                                          session_set, session_get};
    static Session session = {methods};
    if (!out || mode || reserved) return BAD_ARG;
    *out = &session;
    return 0;
}
