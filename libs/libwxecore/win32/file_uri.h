// SPDX-License-Identifier: MIT
// Local drive paths only. No filesystem operations, host resolution or
// deployment side effects. Keep the original and canonical URI in one object.
typedef struct {
    Object base;
    u32 raw_len, length, extension;
    u16 text[];
} FileUri;

static int uri_hex(u16 c) {
    return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
}
static u32 __stdcall create_uri(Object *factory, void *input, void **out) {
    (void)factory;
    if (!out) return POINTER;
    *out = NULL;
    u32 n;
    const u16 *s = WindowsGetStringRawBuffer(input, &n);
    if (!s || n < 3 || n > 32767) return BAD_ARG;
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
    u->length = pos;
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
    return WindowsCreateString(u->text + u->raw_len + 7, u->length - 7, out);
}
static u32 __stdcall uri_extension(FileUri *u, void **out) {
    u32 p = u->extension ? u->extension : u->length;
    return WindowsCreateString(u->text + u->raw_len + p, u->length - p, out);
}
static u32 __stdcall uri_scheme(FileUri *u, void **out) {
    (void)u;
    return WindowsCreateString(L"file", 4, out);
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
    *out = -1;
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
