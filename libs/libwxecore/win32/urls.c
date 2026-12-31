// SPDX-License-Identifier: MIT
// URL components are offsets into the input. WinINet and WinHTTP use
// character counts, including for non-NUL-terminated inputs.
#include "dispatcher.h"

typedef struct {
    u32 size;
    void *scheme;
    u32 scheme_len, kind;
    void *host;
    u32 host_len;
    u16 port;
    void *user;
    u32 user_len;
    void *password;
    u32 password_len;
    void *path;
    u32 path_len;
    void *extra;
    u32 extra_len;
} Components;
_Static_assert(sizeof(Components) == (sizeof(void *) == 4 ? 60 : 104), "URL_COMPONENTS");

typedef struct {
    const void *input;
    u32 width, end;
} Url;
typedef struct {
    u32 at, len;
} Part;
typedef struct {
    Part scheme, host, user, password, path, extra;
    u32 kind;
    u16 port;
} Parsed;

static u32 unit(Url s, u32 pos) {
    if (pos >= s.end)
        return 0;
    return s.width == 1 ? ((const unsigned char *)s.input)[pos] : ((const u16 *)s.input)[pos];
}

static int split_url(Url *url, Parsed *p) {
    Url s = *url;
    if (!s.input || s.end > 65536)
        return 87;
    if (!s.end) {
        s.end = 65536;
        u32 n = 0;
        while (n < s.end && unit(s, n))
            n++;
        if (n == s.end)
            return 12005;
        s.end = n;
        url->end = n;
    }
    for (u32 i = 0; i < s.end; i++) {
        u32 c = unit(s, i);
        if (!c || c < 32 || c == 127 || c == '\\')
            return 12005;
    }
    for (u32 i = 0; i < 4; i++) {
        if ((unit(s, i) | 32) != (u32) "http"[i])
            return 12006;
    }
    int secure = (unit(s, 4) | 32) == 's';
    u32 n = secure ? 5 : 4;
    if (unit(s, n) != ':' || unit(s, n + 1) != '/' || unit(s, n + 2) != '/')
        return 12005;
    p->scheme = (Part){0, n};
    p->kind = secure ? 4 : 3;
    p->port = secure ? 443 : 80;
    u32 host = n + 3, end = host;
    while (end < s.end) {
        u32 c = unit(s, end);
        if (c == '/' || c == '?' || c == '#')
            break;
        if (c == ' ')
            return 12005;
        if (c == '@') {
            if (host != n + 3)
                return 12005;
            u32 colon = host;
            while (colon < end && unit(s, colon) != ':')
                colon++;
            p->user = (Part){host, colon - host};
            if (colon < end)
                p->password = (Part){colon + 1, end - colon - 1};
            host = end + 1;
        }
        end++;
    }
    u32 port = host;
    if (unit(s, host) == '[') {
        while (port < end && unit(s, port) != ']')
            port++;
        if (port == end || port <= host + 1)
            return 12005;
        port++;
    } else {
        while (port < end && unit(s, port) != ':')
            port++;
    }
    if (port == host)
        return 12005;
    p->host = (Part){host, port - host};
    if (port < end) {
        if (unit(s, port++) != ':' || port == end)
            return 12005;
        u32 value = 0;
        for (; port < end; port++) {
            u32 digit = unit(s, port) - '0';
            if (digit > 9 || (value = value * 10 + digit) > 65535)
                return 12005;
        }
        p->port = (u16)value;
    }
    u32 extra = end;
    while (extra < s.end && unit(s, extra) != '?' && unit(s, extra) != '#')
        extra++;
    p->path = (Part){end, extra - end};
    p->extra = (Part){extra, s.end - extra};
    return 0;
}

// Convert an absolute HTTP(S) URL into a host and an origin-form request
// target. The fragment is client-side state and must never reach the server.
int wxe_http_target(const u16 *input, u16 host[254], u16 *port, int *secure, u16 path[16385]) {
    Url url = {input, 2, 0};
    Parsed p = {0};
    int error = split_url(&url, &p);
    if (error)
        return error;
    if (p.user.at || !p.port || p.host.len > 253)
        return 12005;
    for (u32 i = 0; i < p.host.len; i++)
        host[i] = input[p.host.at + i];
    host[p.host.len] = 0;
    *port = p.port;
    *secure = p.kind == 4;
    u32 n = 0;
    if (!p.path.len)
        path[n++] = '/';
    for (u32 i = p.path.at; i < url.end && input[i] != '#'; i++) {
        if (n == 16384)
            return 12005;
        path[n++] = input[i];
    }
    path[n] = 0;
    return 0;
}

// Text that is counted first and written as far as it fits.
typedef struct { void *out; u32 width, used, room; int escape; } Joined;
static void join_unit(Joined *j, u32 c) {
    if (j->used < j->room) {
        if (j->width == 1) ((unsigned char *)j->out)[j->used] = (unsigned char)c;
        else ((u16 *)j->out)[j->used] = (u16)c;
    }
    ++j->used;
}
// One character, whose second half may be next. Returns whether it was used.
static u32 join_escaped(Joined *j, u32 c, u32 next) {
    static const char digits[] = "0123456789ABCDEF";
    u32 count = 1, pair = 0;
    int unsafe = c <= 32 || c >= 127;
    for (const char *p = "\"<>^`{|}\\"; *p; ++p) unsafe |= c == (u32)*p;
    if (!unsafe) {
        join_unit(j, c);
        return 0;
    }
    if (c >= 0xd800 && c < 0xdc00 && next >= 0xdc00 && next < 0xe000) {
        c = 0x10000 + ((c - 0xd800) << 10) + next - 0xdc00;
        pair = 1;
    }
    unsigned char bytes[4] = {(unsigned char)c};
    if (c >= 128) {
        count = c < 0x800 ? 2 : c < 0x10000 ? 3 : 4;
        for (u32 k = count; k-- > 1; c >>= 6) bytes[k] = 0x80 | (c & 63);
        bytes[0] = (unsigned char)((0xf00 >> count) | c);
    }
    for (u32 k = 0; k < count; ++k) {
        join_unit(j, '%');
        join_unit(j, digits[bytes[k] >> 4]);
        join_unit(j, digits[bytes[k] & 15]);
    }
    return pair;
}
static void join(Joined *j, const u16 *s, u32 n, int escape) {
    for (u32 i = 0; i < n; ++i) {
        if (escape && j->escape) i += join_escaped(j, s[i], i + 1 < n ? s[i + 1] : 0);
        else join_unit(j, s[i]);
    }
}
static u32 hex(u32 c) {
    if (c - '0' < 10) return c - '0';
    c |= 32;
    return c - 'a' < 6 ? c - 'a' + 10 : 16;
}
// A component as the caller wants it. Decoding turns %xx into the character
// with that number. An encoded zero stays as it is, for it would end the text.
static u32 component(Url url, Part part, int decode, int escape, void *out, u32 room) {
    Joined j = {out, url.width, 0, room, 0};
    const u32 end = part.at + part.len;
    for (u32 i = part.at; i < end; ++i) {
        u32 c = unit(url, i);
        const u32 high = decode && c == '%' && end - i > 2 ? hex(unit(url, i + 1)) : 16;
        const u32 low = high < 16 ? hex(unit(url, i + 2)) : 16;
        if (low < 16 && (high | low)) {
            c = high << 4 | low;
            i += 2;
        }
        if (escape) i += join_escaped(&j, c, i + 1 < end ? unit(url, i + 1) : 0);
        else join_unit(&j, c);
    }
    return j.used;
}

static int crack(Url url, u32 flags, Components *out, int winhttp) {
    const u32 reject_userpwd = 0x4000, decode = 0x10000000, escape = 0x80000000u;
    // WinINet decodes with ICU_ESCAPE as well, WinHTTP does the opposite.
    const int decoded = (flags & (winhttp ? decode : decode | escape)) != 0, escaped = winhttp && (flags & escape);
    Parsed p = {0};
    int error = !out || out->size != sizeof *out ? 87 :
                (flags & ~(decode | escape | (winhttp ? reject_userpwd : 0))) ? 50 : split_url(&url, &p);
    // Test the presence of the authority separator, including empty userinfo.
    if (!error && (flags & reject_userpwd) && p.user.at)
        error = 12005;
    if (error) {
        SetLastError(error);
        return 0;
    }
    if (!out->extra_len && !out->extra)
        p.path.len += p.extra.len;
    struct Field {
        Part part;
        void **data;
        u32 *len, need;
    } fields[] = {
#define PART(x) {p.x, &out->x, &out->x##_len, p.x.len}
        PART(scheme), PART(host), PART(user), PART(password),
        PART(path),   PART(extra)
#undef PART
    };
    for (u32 i = 0; i < 6; i++) {
        // The scheme and the host are never encoded.
        if (i > 1 && (decoded || escaped)) {
            // What changes needs a buffer of the caller.
            if (!*fields[i].data && *fields[i].len) error = 87;
            fields[i].need = component(url, fields[i].part, decoded, escaped, NULL, 0);
        }
        struct Field f = fields[i];
        if (error != 87 && *f.data && *f.len <= f.need) {
            *f.len = f.need + 1;
            error = 122;
        }
    }
    if (error) {
        SetLastError(error);
        return 0;
    }
    // WinHTTP numbers HTTP and HTTPS as 1/2, WinINet uses 3/4.
    out->kind = winhttp ? p.kind - 2 : p.kind;
    out->port = p.port;
    for (u32 i = 0; i < 6; i++) {
        struct Field f = fields[i];
        if (!*f.data && !*f.len)
            continue;
        const unsigned char *v = (const unsigned char *)url.input + url.width * f.part.at;
        if (*f.data) {
            unsigned char *dst = *f.data;
            u32 bytes = f.need * url.width;
            component(url, f.part, i > 1 && decoded, i > 1 && escaped, dst, f.need);
            dst[bytes] = 0;
            if (url.width == 2)
                dst[bytes + 1] = 0;
        } else {
            *f.data = f.part.len ? (void *)v : NULL;
        }
        *f.len = f.need;
    }
    return 1;
}

int WIN(InternetCrackUrlA, 16) InternetCrackUrlA(const char *input, u32 n, u32 flags, Components *out) {
    return crack((Url){input, 1, n}, flags, out, 0);
}
int WIN(InternetCrackUrlW, 16) InternetCrackUrlW(const u16 *input, u32 n, u32 flags, Components *out) {
    return crack((Url){input, 2, n}, flags, out, 0);
}
int WIN(WinHttpCrackUrl, 16) WinHttpCrackUrl(const u16 *input, u32 n, u32 flags, Components *out) {
    return crack((Url){input, 2, n}, flags, out, 1);
}

// The reverse: a URL from its components, for HTTP and HTTPS.
// Components with a pointer and no length end with their NUL.
static u32 text_length(const u16 *s, u32 n) {
    if (s && !n) while (s[n]) ++n;
    return s ? n : 0;
}
int WIN(WinHttpCreateUrl, 16) WinHttpCreateUrl(const Components *c, u32 flags, u16 *out, u32 *size) {
    const u32 escape = 0x80000000u; // ICU_ESCAPE
    int error = 0, secure = 0;
    if (!c || c->size != sizeof *c || !size || (flags & ~escape)) error = 87;
    if (!error && c->scheme) {
        const u16 *s = c->scheme;
        const u32 n = text_length(s, c->scheme_len);
        secure = n == 5 && (s[4] | 32) == 's';
        if (n != 4 + (u32)secure) error = 12006;
        for (u32 i = 0; i < 4 && !error; ++i)
            if ((s[i] | 32) != (u16)"http"[i]) error = 12006; // ERROR_WINHTTP_UNRECOGNIZED_SCHEME
    } else if (!error) {
        secure = c->kind == 2;
        if (c->kind != 1 && c->kind != 2) error = 12006;
    }
    const u32 host = error ? 0 : text_length(c->host, c->host_len);
    if (!error && (!host || (c->password && !c->user))) error = 87;
    if (error) {
        SetLastError(error);
        return 0;
    }
    Joined j = {out, 2, 0, out ? *size : 0, flags == escape};
    join(&j, L"https", 4 + (u32)secure, 0);
    join(&j, L"://", 3, 0);
    if (c->user) {
        join(&j, c->user, text_length(c->user, c->user_len), 0);
        if (c->password) {
            join_unit(&j, ':');
            join(&j, c->password, text_length(c->password, c->password_len), 0);
        }
        join_unit(&j, '@');
    }
    join(&j, c->host, host, 0);
    if (c->port && c->port != (secure ? 443 : 80)) {
        u32 at = 5;
        u16 digits[5];
        for (u32 v = c->port; v; v /= 10) digits[--at] = (u16)('0' + v % 10);
        join_unit(&j, ':');
        join(&j, digits + at, 5 - at, 0);
    }
    const u32 path = text_length(c->path, c->path_len);
    if (path && *(const u16 *)c->path != '/') join_unit(&j, '/');
    join(&j, c->path, path, 1);
    join(&j, c->extra, text_length(c->extra, c->extra_len), 1);
    if (j.used >= j.room) {
        *size = j.used + 1;
        SetLastError(122);
        return 0;
    }
    out[j.used] = 0;
    *size = j.used;
    return 1;
}

// Zone queries stay conservative. WXE has no local/trusted URL mappings
// and cannot delegate URL actions to an external policy provider.
#ifdef _M_IX86
void *malloc(size_t);
void free(void *);
#else
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
static void *malloc(size_t n) { return HeapAlloc(GetProcessHeap(), 8, n); }
static void free(void *p) { HeapFree(GetProcessHeap(), 0, p); }
#endif

#define E_POINTER 0x80004003u
#define E_INVALIDARG 0x80070057u
#define E_NOTIMPL 0x80004001u
typedef struct Manager {
    const void *const *vtable;
    u32 refs;
} Manager;

static u32 __stdcall retain(Manager *m) { return __atomic_add_fetch(&m->refs, 1, __ATOMIC_RELAXED); }
static u32 __stdcall release(Manager *m) {
    u32 rest = __atomic_sub_fetch(&m->refs, 1, __ATOMIC_ACQ_REL);
    if (!rest)
        free(m);
    return rest;
}
static u32 __stdcall query(Manager *m, const unsigned char *iid, void **out) {
    if (!out)
        return E_POINTER;
    *out = NULL;
    if (!iid)
        return E_INVALIDARG;
    static const unsigned char ids[][16] = {
        {0, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46},
        {0xee, 0xc9, 0xea, 0x79, 0xf9, 0xba, 0xce, 0x11, 0x8c, 0x82, 0, 0xaa, 0, 0x4b, 0xa9, 0x0b}};
    for (unsigned i = 0; i < 2; i++) {
        unsigned n = 0;
        while (n < 16 && iid[n] == ids[i][n])
            n++;
        if (n == 16) {
            retain(m);
            *out = m;
            return 0;
        }
    }
    return 0x80004002u;
}
static u32 __stdcall set_site(Manager *m, void *site) {
    (void)m;
    return site ? E_NOTIMPL : 0;
}
static u32 __stdcall get_site(Manager *m, void **out) {
    (void)m;
    if (!out)
        return E_POINTER;
    *out = NULL;
    return 1;
}
static int slash(u16 c) { return c == '/' || c == '\\'; }
static int drive_path(const u16 *s) { return (s[0] | 32) >= 'a' && (s[0] | 32) <= 'z' && (s[1] == ':' || s[1] == '|'); }
// 1 for a file on this computer, 2 for one on another, 0 for anything else.
static int file_place(const u16 *s) {
    static const char scheme[] = "file:", self[] = "localhost";
    u32 i = 0, slashes = 0;
    if (drive_path(s)) return 1;
    if (slash(s[0]) && slash(s[1])) return 2;
    while (i < 5 && (scheme[i] == ':' ? s[i] : s[i] | 32) == scheme[i]) ++i;
    if (i < 5) return 0;
    for (s += 5; slash(s[slashes]); ++slashes);
    s += slashes;
    if (drive_path(s) || slashes == 1 || slashes == 3) return 1;
    if (slashes != 2) return slashes > 3 ? 2 : 0;
    for (i = 0; i < 9 && (s[i] | 32) == self[i]; ++i);
    return *s ? (i == 9 && slash(s[9]) ? 1 : 2) : 0;
}
static u32 __stdcall map_zone(Manager *m, const u16 *input, u32 *zone, u32 flags) {
    (void)m;
    if (!zone)
        return E_POINTER;
    *zone = 4; // URLZONE_UNTRUSTED, also on failure.
    if (!input || !*input)
        return E_INVALIDARG;
    // There are no alternate streams, so no file carries the mark of a zone.
    // Checking for a saved mark (0x400) or not (1) gives the same answer.
    if (flags & ~(1u | 2u | 0x80u | 0x100u | 0x400u | 0x800u | 0x1000u | 0x4000u))
        return E_NOTIMPL;
    int place = file_place(input);
    if (place == 1) {
        *zone = 0; // URLZONE_LOCAL_MACHINE
        return 0;
    }
    Parsed p = {0};
    Url url = {input, 2, 0};
    if (!place && split_url(&url, &p))
        return 0x800c0002u;
    if (!(flags & 0x100))
        *zone = 3; // URLZONE_INTERNET
    return 0;
}
// The scheme, the name of the computer and the zone. Programs compare these
// bytes to decide whether two addresses belong together.
static u32 __stdcall security_id(Manager *m, const u16 *url, unsigned char *out, u32 *size, uintptr_t reserved) {
    static const char file[] = "file";
    (void)reserved; // an optional suffix of the domain
    if (!url || !out || !size) return E_INVALIDARG;
    u32 zone, hr = map_zone(m, url, &zone, 0);
    if (hr) return hr;
    Parsed p = {0};
    Url parsed = {url, 2, 0};
    const u16 *host = url;
    u32 length = 0;
    int place = file_place(url);
    if (!place) {
        split_url(&parsed, &p); // map_zone has accepted it
        host += p.host.at;
        length = p.host.len;
    } else if (place == 2) {
        if (!slash(*host)) host += 5;
        while (slash(*host)) ++host;
        while (host[length] && !slash(host[length])) ++length;
    }
    u32 scheme = place ? 4 : p.scheme.len, need = scheme + 1 + length + 4;
    if (*size < need) return 0x8007007au; // ERROR_INSUFFICIENT_BUFFER
    for (u32 i = 0; i < scheme; ++i) *out++ = place ? (unsigned char)file[i] : (unsigned char)(url[i] | 32);
    *out++ = ':';
    for (u32 i = 0; i < length; ++i) {
        u16 c = host[i];
        *out++ = c >= 'A' && c <= 'Z' ? (unsigned char)(c | 32) : c < 128 ? (unsigned char)c : '?';
    }
    for (u32 i = 0; i < 4; ++i) *out++ = (unsigned char)(zone >> 8 * i);
    *size = need;
    return 0;
}
static u32 __stdcall action(Manager *m, const u16 *url, u32 id, unsigned char *policy, u32 n, void *context,
                            u32 context_len, u32 flags, u32 reserved) {
    (void)m;
    (void)id;
    (void)context;
    (void)context_len;
    (void)flags;
    if (!url || !policy || n < 4 || reserved)
        return E_INVALIDARG;
    policy[0] = 3; // URLPOLICY_DISALLOW
    policy[1] = policy[2] = policy[3] = 0;
    return 1; // S_FALSE
}
static u32 __stdcall custom(Manager *m, const u16 *url, const void *key, void **out, u32 *size, void *ctx,
                            u32 n, u32 reserved) {
    (void)m;
    (void)url;
    (void)key;
    (void)ctx;
    (void)n;
    (void)reserved;
    if (out)
        *out = NULL;
    if (size)
        *size = 0;
    return E_NOTIMPL;
}
static u32 __stdcall set_mapping(Manager *m, u32 zone, const u16 *pattern, u32 flags) {
    (void)m;
    (void)zone;
    (void)pattern;
    (void)flags;
    return E_NOTIMPL;
}
static u32 __stdcall mappings(Manager *m, u32 zone, void **out, u32 flags) {
    (void)m;
    (void)zone;
    (void)flags;
    if (out)
        *out = NULL;
    return E_NOTIMPL;
}
u32 WIN(CoInternetCreateSecurityManager, 12)
    CoInternetCreateSecurityManager(void *provider, Manager **out, u32 reserved) {
    if (!out)
        return E_POINTER;
    *out = NULL;
    if (reserved)
        return E_INVALIDARG;
    if (provider)
        return E_NOTIMPL;
    static const void *const methods[] = {query,       retain, release, set_site,    get_site, map_zone,
                                          security_id, action, custom,  set_mapping, mappings};
    Manager *m = malloc(sizeof *m);
    if (!m)
        return 0x8007000eu;
    *m = (Manager){methods, 1};
    *out = m;
    return 0;
}

// There is no store of default programs per user yet. Callers get the answer
// of a system without this class and use the merged class registry instead.
__declspec(dllexport) u32 __stdcall SHCreateAssociationRegistration(const void *iid, void **out) {
    if (!iid || !out) return 0x80070057u; // E_INVALIDARG
    *out = 0;
    return 0x80040154u; // REGDB_E_CLASSNOTREG
}
