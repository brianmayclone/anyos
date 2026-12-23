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

static int crack(Url url, u32 flags, Components *out, int winhttp) {
    const u32 reject_userpwd = 0x4000;
    Parsed p = {0};
    int error = !out || out->size != sizeof *out ? 87 :
                (flags & ~(winhttp ? reject_userpwd : 0)) ? 50 : split_url(&url, &p);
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
        u32 *len;
    } fields[] = {
#define PART(x) {p.x, &out->x, &out->x##_len}
        PART(scheme), PART(host), PART(user), PART(password),
        PART(path),   PART(extra)
#undef PART
    };
    for (u32 i = 0; i < 6; i++) {
        struct Field f = fields[i];
        if (*f.data && *f.len <= f.part.len) {
            *f.len = f.part.len + 1;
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
            u32 bytes = f.part.len * url.width;
            for (u32 j = 0; j < bytes; j++)
                dst[j] = v[j];
            dst[bytes] = 0;
            if (url.width == 2)
                dst[bytes + 1] = 0;
        } else {
            *f.data = f.part.len ? (void *)v : NULL;
        }
        *f.len = f.part.len;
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
static u32 __stdcall map_zone(Manager *m, const u16 *input, u32 *zone, u32 flags) {
    (void)m;
    if (!zone)
        return E_POINTER;
    *zone = 4; // URLZONE_UNTRUSTED, also on failure.
    if (!input || !*input)
        return E_INVALIDARG;
    if (flags & ~(1u | 0x100u | 0x800u | 0x1000u | 0x4000u))
        return E_NOTIMPL;
    Parsed p = {0};
    Url url = {input, 2, 0};
    if (split_url(&url, &p))
        return 0x800c0002u;
    if (!(flags & 0x100))
        *zone = 3; // URLZONE_INTERNET
    return 0;
}
static u32 __stdcall security_id(Manager *m, const u16 *url, void *out, u32 *size, uintptr_t reserved) {
    (void)m;
    (void)url;
    (void)out;
    (void)size;
    (void)reserved;
    return E_NOTIMPL;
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
