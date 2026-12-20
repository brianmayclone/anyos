// SPDX-License-Identifier: MIT
// Local drive paths, HTTP(S) and package asset URIs. No filesystem operations, host resolution or
// deployment side effects. Keep the original and canonical URI in one object.
typedef struct {
    Object base;
    u32 raw_len, length, extension, scheme, host_len, path, query, fragment;
    int port;
    u16 text[];
} FileUri;

static int uri_hex(u16 c) {
    return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
}
// ASCII DNS or package identity authorities. Do not silently drop userinfo,
// invalid ports or ambiguous separators when normalizing an address.
static u32 absolute_uri(const u16 *s, u32 n, u32 scheme, void **out) {
    // A package authority may be omitted. Parsing a reference does not
    // resolve its package or give the caller access to package files.
    int package = scheme == 7 || scheme == 11;
    u32 start = scheme + 3;
    if (n <= start || s[scheme+1] != '/' || s[scheme+2] != '/') return BAD_ARG;
    u32 i = start, label = 0;
    while (i < n && s[i] != ':' && s[i] != '/' && s[i] != '?' && s[i] != '#') {
        u16 c = wxe_uppercase(s[i]);
        if (package) {
            if (!(c >= 'A' && c <= 'Z') && !(c >= '0' && c <= '9') &&
                c != '-' && c != '.') return BAD_ARG;
        } else if (c == '.') {
            if (!label || s[i-1] == '-') return BAD_ARG;
            label = 0;
        } else {
            if (!(c >= 'A' && c <= 'Z') && !(c >= '0' && c <= '9') &&
                !(label && c == '-')) return BAD_ARG;
            if (++label > 63) return BAD_ARG;
        }
        ++i;
    }
    if (package) {
        if (i - start > 50 || (i != start && i - start < 3) || (i < n && s[i] == ':'))
            return BAD_ARG;
    } else if (!label || s[i-1] == '-' || i - start > 253) return BAD_ARG;
    u32 end = i, default_port = scheme == 5 ? 443 : 80, port = default_port;
    if (i < n && s[i] == ':') {
        ++i;
        port = 0;
        while (i < n && s[i] >= '0' && s[i] <= '9') {
            port = 10 * port + s[i++] - '0';
            if (port > 65535) return BAD_ARG;
        }
        if (!port || (i < n && s[i] != '/' && s[i] != '?' && s[i] != '#')) return BAD_ARG;
    }
    FileUri *u = malloc(sizeof *u + (4 * n + 1) * sizeof(u16));
    if (!u) return NOMEM;
    u->base = (Object){methods(URI), 1, URI, NULL, NULL};
    u->raw_len = n;
    u->scheme = scheme;
    u->host_len = end - start;
    u->port = package ? -1 : (int)port;
    for (u32 j = 0; j < n; ++j) u->text[j] = s[j];
    u16 *dst = u->text + n;
    for (u32 j = 0; j < end; ++j)
        dst[j] = s[j] >= 'A' && s[j] <= 'Z' ? s[j] + 32 : s[j];
    u32 pos = end;
    if (port != default_port) {
        dst[pos++] = ':';
        u32 first = pos;
        do { dst[pos++] = '0' + port % 10; } while ((port /= 10));
        for (u32 j = 0; j < (pos - first) / 2; ++j) {
            u16 tmp = dst[first+j];
            dst[first+j] = dst[pos-1-j];
            dst[pos-1-j] = tmp;
        }
    }
    u->path = pos;
    if (i == n || s[i] != '/') dst[pos++] = '/';
    u->extension = u->query = u->fragment = 0;
    for (; i < n; ++i) {
        u16 c = s[i];
        if (c < 32 || c >= 127 || c == 92 ||
            (c == '%' && (i + 2 >= n || !uri_hex(s[i+1]) || !uri_hex(s[i+2])))) {
            free(u);
            return BAD_ARG;
        }
        if (c == '#' && !u->fragment) u->fragment = pos;
        if (!u->fragment && !u->query) {
            if (c == '?') u->query = pos;
            if (c == '/') u->extension = 0;
            if (c == '.') u->extension = pos;
        }
        if (c == ' ') {
            dst[pos++] = '%';
            dst[pos++] = '2';
            c = '0';
        }
        dst[pos++] = c;
    }
    if (!u->fragment) u->fragment = pos;
    if (!u->query) u->query = u->fragment;
    u->length = pos;
    *out = u;
    return 0;
}
static u32 __stdcall create_uri(Object *factory, void *input, void **out) {
    (void)factory;
    if (!out) return POINTER;
    *out = NULL;
    u32 n;
    const u16 *s = WindowsGetStringRawBuffer(input, &n);
    if (!s || n < 3 || n > 32767) return BAD_ARG;
    if (n >= 5 && wxe_uppercase(s[0]) == 'H' && wxe_uppercase(s[1]) == 'T' &&
        wxe_uppercase(s[2]) == 'T' && wxe_uppercase(s[3]) == 'P') {
        if (s[4] == ':') return absolute_uri(s, n, 4, out);
        if (n >= 6 && wxe_uppercase(s[4]) == 'S' && s[5] == ':') return absolute_uri(s, n, 5, out);
    }
    if (n >= 8 && wxe_uppercase(s[0]) == 'M') {
        u32 i = 0;
        while (i < n && i < 11 && wxe_uppercase(s[i]) == L"MS-APPX-WEB"[i]) ++i;
        if ((i == 7 || i == 11) && i < n && s[i] == ':') return absolute_uri(s, n, i, out);
    }
    u32 start = 0;
    if (n >= 8 && s[4] == ':') {
        for (u32 i = 0; i < 8; ++i)
            if (wxe_uppercase(s[i]) != L"FILE:///"[i]) return NOT_IMPL;
        start = 8;
    }
    if (n < start + 3 || wxe_uppercase(s[start]) < 'A' || wxe_uppercase(s[start]) > 'Z' ||
        s[start + 1] != ':' || (s[start + 2] != '/' && s[start + 2] != '\\')) return BAD_ARG;
    FileUri *u = malloc(sizeof *u + (8 + 4 * n) * sizeof(u16));
    if (!u) return NOMEM;
    u->base = (Object){methods(URI), 1, URI, NULL, NULL};
    u->raw_len = n;
    for (u32 i = 0; i < n; ++i) u->text[i] = s[i];
    u16 *dst = u->text + n;
    for (u32 i = 0; i < 8; ++i) dst[i] = L"file:///"[i];
    u->scheme = 4;
    u->host_len = 0;
    u->port = -1;
    u->path = 7;
    u32 pos = 8, component = 8;
    u->extension = 0;
    for (u32 i = start; i < n; ++i) {
        u16 c = s[i];
        if (c < 32 || c == 127 || (c == ':' && i != start + 1)) {
            free(u);
            return BAD_ARG;
        }
        if (c == '/' || c == '\\') {
            if ((pos == component + 1 && dst[component] == '.') ||
                (pos == component + 2 && dst[component] == '.' && dst[component + 1] == '.')) {
                free(u);
                return NOT_IMPL;
            }
            c = '/';
            component = pos + 1;
            u->extension = 0;
        } else if (c == '.') {
            u->extension = pos;
        } else if (c == ' ' || c == '#' || c == '?' || c == '%') {
            if (start && (c == '#' || c == '?')) {
                free(u);
                return NOT_IMPL;
            }
            if (c != '%' || !start || i + 2 >= n || !uri_hex(s[i+1]) || !uri_hex(s[i+2])) {
                dst[pos++] = '%';
                dst[pos++] = L"0123456789ABCDEF"[c >> 4];
                c = L"0123456789ABCDEF"[c & 15];
            }
        }
        dst[pos++] = c;
    }
    u->query = u->fragment = u->length = pos;
    *out = u;
    return 0;
}
static u32 __stdcall uri_absolute(FileUri *u, void **out) {
    return WindowsCreateString(u->text + u->raw_len, u->length, out);
}
static u32 __stdcall uri_raw(FileUri *u, void **out) {
    return WindowsCreateString(u->text, u->raw_len, out);
}
static u32 __stdcall uri_path(FileUri *u, void **out) {
    return WindowsCreateString(u->text + u->raw_len + u->path, u->query - u->path, out);
}
static u32 __stdcall uri_extension(FileUri *u, void **out) {
    u32 p = u->extension ? u->extension : u->query;
    return WindowsCreateString(u->text + u->raw_len + p, u->query - p, out);
}
static u32 __stdcall uri_scheme(FileUri *u, void **out) {
    return WindowsCreateString(u->text + u->raw_len, u->scheme, out);
}
static u32 __stdcall uri_host(FileUri *u, void **out) {
    return WindowsCreateString(u->text + u->raw_len + u->scheme + 3, u->host_len, out);
}
static u32 __stdcall uri_query(FileUri *u, void **out) {
    return WindowsCreateString(u->text + u->raw_len + u->query, u->fragment - u->query, out);
}
static u32 __stdcall uri_fragment(FileUri *u, void **out) {
    return WindowsCreateString(u->text + u->raw_len + u->fragment, u->length - u->fragment, out);
}
static u32 __stdcall uri_empty(FileUri *u, void **out) {
    (void)u;
    if (!out) return POINTER;
    *out = NULL;
    return 0;
}
static u32 __stdcall uri_port(FileUri *u, int *out) {
    (void)u;
    if (!out) return POINTER;
    *out = u->port;
    return 0;
}
static u32 __stdcall uri_suspicious(FileUri *u, u8 *out) {
    (void)u;
    if (!out) return POINTER;
    *out = 0;
    return 0;
}
static u32 __stdcall uri_equal(FileUri *u, FileUri *other, u8 *out) {
    if (!out) return POINTER;
    *out = 0;
    if (!other) return BAD_ARG;
    if (other->base.table != u->base.table) return NOT_IMPL;
    if (u->length != other->length) return 0;
    for (u32 i = 0; i < u->length; ++i)
        if (u->text[u->raw_len + i] != other->text[other->raw_len + i]) return 0;
    *out = 1;
    return 0;
}
