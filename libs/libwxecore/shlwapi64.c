// SPDX-License-Identifier: MIT
// SHLWAPI strings, paths and URLs of the PE32+ profile. The URL parser is
// shared with PE32.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t u32;
typedef uint16_t u16;
#define WIN(name, bytes) __attribute__((dllexport))
void *malloc(size_t);
void free(void *);
void *LocalAlloc(u32, size_t);
void CoTaskMemFree(void *);
void SetLastError(u32);
u16 *CharLowerW(u16 *);
__declspec(dllimport) int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
__declspec(dllimport) u32 FlsAlloc(void *);
__declspec(dllimport) void *FlsGetValue(u32);
__declspec(dllimport) int FlsSetValue(u32, void *);
u32 RegDeleteTreeW(uintptr_t, const u16 *);
u32 RegDeleteKeyW(uintptr_t, const u16 *);
u32 RegGetValueW(uintptr_t, const u16 *, const u16 *, u32, u32 *, void *, u32 *);
#include "win32/shlwapi_urls.h"
enum { BAD_ARG = 0x80070057u, SMALL = 0x8007007au, FALSE_RESULT = 1 };

static u16 fold(u16 c) {
    return c < 128 ? (c >= 'A' && c <= 'Z' ? c + 32 : c) : (u16)(uintptr_t)CharLowerW((u16 *)(uintptr_t)c);
}
WIN(StrChrW, 0) u16 *StrChrW(const u16 *s, u16 c) {
    for (; s && *s; ++s) if (*s == c) return (u16 *)s;
    return NULL;
}
WIN(StrStrW, 0) u16 *StrStrW(const u16 *s, const u16 *part) {
    if (!s || !part || !*part) return NULL;
    for (; *s; ++s) {
        u32 n = 0;
        while (part[n] && s[n] == part[n]) ++n;
        if (!part[n]) return (u16 *)s;
    }
    return NULL;
}
WIN(StrStrIW, 0) u16 *StrStrIW(const u16 *s, const u16 *part) {
    if (!s || !part || !*part) return NULL;
    for (; *s; ++s) {
        u32 n = 0;
        while (part[n] && fold(s[n]) == fold(part[n])) ++n;
        if (!part[n]) return (u16 *)s;
    }
    return NULL;
}
WIN(StrStrIA, 0) char *StrStrIA(const char *s, const char *part) {
    if (!s || !part || !*part) return NULL;
    for (; *s; ++s) {
        u32 n = 0;
        while (part[n]) {
            char a = s[n], b = part[n];
            if (a >= 'A' && a <= 'Z') a += 32;
            if (b >= 'A' && b <= 'Z') b += 32;
            if (a != b) break;
            ++n;
        }
        if (!part[n]) return (char *)s;
    }
    return NULL;
}
// The caller releases both copies with LocalFree.
WIN(StrDupW, 0) u16 *StrDupW(const u16 *s) {
    size_t n = 0;
    if (!s) return NULL;
    while (s[n++]) {}
    u16 *copy = LocalAlloc(0, n * 2);
    if (copy) __builtin_memcpy(copy, s, n * 2);
    return copy;
}
WIN(StrDupA, 0) char *StrDupA(const char *s) {
    size_t n = 0;
    if (!s) return NULL;
    while (s[n++]) {}
    char *copy = LocalAlloc(0, n);
    if (copy) __builtin_memcpy(copy, s, n);
    return copy;
}
int WIN(StrToIntW, 0) StrToIntW(const u16 *s) {
    u32 v = 0;
    if (!s) return 0;
    int negative = *s == '-';
    for (s += negative; *s >= '0' && *s <= '9'; ++s) v = v * 10 + *s - '0';
    return (int)(negative ? 0 - v : v);
}
int WIN(StrToIntExA, 0) StrToIntExA(const char *s, u32 flags, int *out) {
    if (!s || !out || flags > 1) return 0;
    while (*s == ' ' || (*s >= 9 && *s <= 13)) ++s;
    int negative = *s == '-', digits = 0;
    if (*s == '-' || *s == '+') ++s;
    u32 v = 0;
    if ((flags & 1) && s[0] == '0' && (s[1] | 32) == 'x') { // STIF_SUPPORT_HEX, never negative
        negative = 0;
        for (s += 2;; ++s, ++digits) {
            int d = shu_hex((u16)(uint8_t)*s);
            if (d < 0) break;
            v = v * 16 + (u32)d;
        }
    } else for (; *s >= '0' && *s <= '9'; ++s, ++digits) v = v * 10 + (u32)(*s - '0');
    if (!digits) return 0;
    *out = (int)(negative ? 0 - v : v);
    return 1;
}

typedef struct {
    u32 kind;
    union { u16 *wide; u32 offset; char text[260]; };
} StrRet64;
_Static_assert(offsetof(StrRet64, wide) == 8, "STRRET");
u32 WIN(StrRetToBufW, 0) StrRetToBufW(StrRet64 *value, const u16 *item, u16 *out, u32 cap) {
    if (!value || !out || !cap) return BAD_ARG;
    out[0] = 0;
    if (!value->kind) {
        u16 *s = value->wide;
        u32 n = 0;
        if (!s) return BAD_ARG;
        for (; n < cap - 1 && s[n]; ++n) out[n] = s[n];
        out[n] = 0;
        u32 hr = s[n] ? SMALL : 0;
        value->wide = NULL;
        CoTaskMemFree(s);
        return hr;
    }
    const char *s = value->kind == 2 ? value->text
        : value->kind == 1 && item && value->offset >= 2 && value->offset < *item ? (const char *)item + value->offset : NULL;
    u32 limit = value->kind == 2 ? 260 : s ? *item - value->offset : 0, n = 0;
    while (n < limit && s[n]) ++n;
    if (n == limit) return BAD_ARG;
    return MultiByteToWideChar(0, 0, s, (int)n + 1, out, (int)cap) ? 0 : (out[0] = 0, SMALL);
}

// ---- Paths
WIN(PathRemoveBackslashW, 0) u16 *PathRemoveBackslashW(u16 *path) {
    if (!path) return NULL;
    u32 n = 0;
    while (path[n]) ++n;
    if (!n) return path;
    int root = (n == 3 && path[1] == ':') || n == 1;
    if (path[n - 1] == '\\' && !root) path[n - 1] = 0;
    return path + n - 1;
}
void WIN(PathRemoveBlanksW, 0) PathRemoveBlanksW(u16 *path) {
    if (!path) return;
    u32 from = 0, n = 0;
    while (path[from] == ' ') ++from;
    while ((path[n] = path[from + n])) ++n;
    while (n && path[n - 1] == ' ') path[--n] = 0;
}
int WIN(PathIsFileSpecW, 0) PathIsFileSpecW(const u16 *path) {
    if (!path) return 0;
    for (; *path; ++path) if (*path == '\\' || *path == ':') return 0;
    return 1;
}
int WIN(PathMakePrettyW, 0) PathMakePrettyW(u16 *path) {
    if (!path) return 0;
    for (const u16 *p = path; *p; ++p) if (*p >= 'a' && *p <= 'z') return 0;
    CharLowerW(path);
    if (*path) *path = (u16)(*path >= 'a' && *path <= 'z' ? *path - 32 : *path);
    return 1;
}
// Shorten to C:\front...\name.ext, or cut the name when it alone is too long.
int WIN(PathCompactPathExW, 0) PathCompactPathExW(u16 *out, const u16 *path, u32 cap, u32 flags) {
    (void)flags;
    if (!out || !path) return 0;
    if (!cap) return 1;
    u32 n = 0, name = 0;
    for (; path[n]; ++n) if ((path[n] == '\\' || path[n] == '/') && path[n + 1]) name = n;
    u32 room = cap - 1;
    if (n <= room) {
        __builtin_memcpy(out, path, (n + 1) * 2);
        return 1;
    }
    u32 tail = n - name, used = 0;
    if (name && tail + 3 <= room) {
        for (; used < room - tail - 3; ++used) out[used] = path[used];
        for (int i = 0; i < 3; ++i) out[used++] = '.';
        while (name < n) out[used++] = path[name++];
    } else {
        if (name) { // keep the end of the path recognizable
            for (int i = 0; i < 3 && used < room; ++i) out[used++] = '.';
        }
        u32 stop = room >= used + 3 ? room - 3 : room;
        while (used < stop && name < n) out[used++] = path[name++];
        if (name < n) while (used < room) out[used++] = '.';
    }
    out[used] = 0;
    return 1;
}

// ---- URLs
u32 WIN(UrlEscapeW, 0) UrlEscapeW(const u16 *url, u16 *out, u32 *size, u32 flags) {
    enum { SPACES_ONLY = 0x04000000, PERCENT = 0x1000, SEGMENT_ONLY = 0x2000, KEEP_QUERY = 0x02000000, UTF8 = 0x40000 };
    static const char digits[] = "0123456789ABCDEF";
    if (!url || !out || !size || !*size) return BAD_ARG;
    u32 n = shu_length(url), used = 0;
    if (n == UINT32_MAX) return BAD_ARG;
    u16 *tmp = malloc((9 * (size_t)n + 1) * 2);
    if (!tmp) return SHU_NOMEM;
    int query = 0;
    for (u32 i = 0; i < n; ++i) {
        u32 c = url[i];
        if ((c == '?' && !(flags & SEGMENT_ONLY)) || (c == '#' && !(flags & SEGMENT_ONLY))) query = 1;
        int unsafe = c == ' ' || (!(flags & SPACES_ONLY) &&
            (c < 32 || c == '"' || c == '<' || c == '>' || c == '\\' || c == '^' || c == '`' || c == '{' || c == '|' ||
             c == '}' || (c >= 127 && (c < 256 || (flags & UTF8))) || (c == '%' && (flags & PERCENT)) ||
             ((c == '#' || c == '?' || c == '/' || c == ';') && (flags & SEGMENT_ONLY))));
        if (!unsafe || (query && !(flags & UTF8) && !(flags & PERCENT))) { tmp[used++] = (u16)c; continue; }
        uint8_t bytes[4];
        u32 count = 1;
        if (c < 128 || !(flags & UTF8)) bytes[0] = (uint8_t)c;
        else {
            if (c >= 0xd800 && c < 0xdc00 && url[i + 1] >= 0xdc00 && url[i + 1] < 0xe000)
                c = 0x10000 + ((c - 0xd800) << 10) + url[++i] - 0xdc00;
            count = c < 0x800 ? 2 : c < 0x10000 ? 3 : 4;
            for (u32 k = count; k-- > 1; c >>= 6) bytes[k] = 0x80 | (c & 63);
            bytes[0] = (uint8_t)((0xf00 >> count) | c);
        }
        for (u32 k = 0; k < count; ++k) {
            tmp[used++] = '%';
            tmp[used++] = digits[bytes[k] >> 4];
            tmp[used++] = digits[bytes[k] & 15];
        }
    }
    u32 hr = shu_copy(out, size, tmp, used);
    free(tmp);
    return hr;
}
typedef struct { u32 scheme, user, password, host, port, path, query, end; int authority, has_user, has_password, has_port; } UrlParts;
static int split_url(const u16 *s, UrlParts *p) {
    *p = (UrlParts){0};
    if (!(p->scheme = shu_protocol(s))) return 0;
    u32 at = p->scheme + 1;
    if (s[at] == '/' && s[at + 1] == '/') {
        p->authority = 1;
        at += 2;
        u32 end = at, mark = 0;
        for (; s[end] && s[end] != '/' && s[end] != '\\' && s[end] != '?' && s[end] != '#'; ++end)
            if (s[end] == '@') mark = end;
        p->user = p->password = p->host = at;
        if (mark) {
            p->has_user = 1;
            p->host = mark + 1;
            for (u32 i = at; i < mark; ++i) if (s[i] == ':') { p->has_password = 1; p->password = i + 1; break; }
        }
        p->port = p->path = end;
        for (u32 i = end; i > p->host; --i) {
            if (s[i - 1] == ']') break; // IPv6 literal
            if (s[i - 1] == ':') { p->has_port = 1; p->port = i; break; }
        }
        at = end;
    }
    p->path = at;
    while (s[at] && s[at] != '?' && s[at] != '#') ++at;
    p->query = at;
    while (s[at]) ++at;
    p->end = at;
    return 1;
}
u32 WIN(UrlGetPartW, 0) UrlGetPartW(const u16 *url, u16 *out, u32 *size, u32 part, u32 flags) {
    UrlParts p;
    if (!url || !out || !size || !*size || !part || part > 6 || (flags & ~1u)) return BAD_ARG;
    if (!split_url(url, &p)) return BAD_ARG;
    u32 from = 0, to = 0, found = 0;
    switch (part) {
    case 1: to = p.scheme; found = 1; break;
    case 2: from = p.host; to = p.has_port ? p.port - 1 : p.path; found = p.authority; break;
    case 3: from = p.user; to = p.has_password ? p.password - 1 : p.host - 1; found = p.has_user; break;
    case 4: from = p.password; to = p.host - 1; found = p.has_password; break;
    case 5: from = p.port; to = p.path; found = p.has_port; break;
    case 6:
        from = p.query + 1, to = p.query;
        if (url[p.query] == '?') for (to = from; url[to] && url[to] != '#'; ++to) {}
        found = url[p.query] == '?';
        break;
    }
    if (!found) { *out = 0; *size = 0; return FALSE_RESULT; }
    if (!(flags & 1) || part == 1) return shu_copy(out, size, url + from, to - from);
    // URL_PARTFLAG_KEEPSCHEME
    u16 *tmp = malloc(((size_t)p.scheme + 1 + to - from) * 2);
    if (!tmp) return SHU_NOMEM;
    __builtin_memcpy(tmp, url, (p.scheme + 1) * 2);
    __builtin_memcpy(tmp + p.scheme + 1, url + from, (to - from) * 2);
    u32 hr = shu_copy(out, size, tmp, p.scheme + 1 + to - from);
    free(tmp);
    return hr;
}
// Lower-case scheme and host, forward slashes and resolved dot segments.
u32 WIN(UrlCanonicalizeW, 0) UrlCanonicalizeW(const u16 *url, u16 *out, u32 *size, u32 flags) {
    enum { DONT_SIMPLIFY = 0x08000000, ESCAPE_UNSAFE = 0x20000000, UNESCAPE = 0x10000000, FILE_PATH = 0x00010000 };
    UrlParts p;
    if (!url || !out || !size || !*size) return BAD_ARG;
    if (!split_url(url, &p)) {
        if (shu_drive(url) || (url[0] == '\\' && url[1] == '\\')) return UrlCreateFromPathW(url, out, size, 0) & 0x80000000u ? SHU_SMALL : 0;
        u32 n = shu_length(url);
        return n == UINT32_MAX ? BAD_ARG : shu_copy(out, size, url, n);
    }
    u16 *tmp = malloc(((size_t)p.end + 2) * 2);
    if (!tmp) return SHU_NOMEM;
    int file = shu_file(url);
    for (u32 i = 0; i < p.end; ++i) {
        u16 c = url[i];
        if (i < p.path && c >= 'A' && c <= 'Z' && (i < p.scheme || i >= p.host)) c += 32;
        if (c == '\\' && i < p.query && (p.authority || file)) c = '/';
        tmp[i] = c;
    }
    u32 n = p.path;
    if (p.authority && tmp[p.path] == '/' && !(flags & DONT_SIMPLIFY)) {
        for (u32 i = p.path; i < p.query;) {
            u32 e = i + 1;
            while (e < p.query && tmp[e] != '/') ++e;
            int dot = e - i == 2 && tmp[i + 1] == '.', up = e - i == 3 && tmp[i + 1] == '.' && tmp[i + 2] == '.';
            if (up) while (n > p.path && tmp[--n] != '/') {}
            if (up || dot) { if (e == p.query) tmp[n++] = '/'; }
            else while (i < e) tmp[n++] = tmp[i++];
            i = e;
        }
    } else n = p.query;
    if (p.authority && n == p.path && p.query == p.path && !file) {
        // http://host becomes http://host/
        for (u32 i = p.end; i > p.query; --i) tmp[i] = tmp[i - 1];
        tmp[n++] = '/';
        for (u32 i = p.query; i < p.end; ++i) tmp[n++] = tmp[i + 1];
    } else for (u32 i = p.query; i < p.end; ++i) tmp[n++] = tmp[i];
    while (n && tmp[n - 1] <= 32) --n;
    tmp[n] = 0;
    u32 hr;
    if (flags & UNESCAPE) hr = UrlUnescapeW(tmp, out, size, 0);
    else if (flags & (ESCAPE_UNSAFE | 0x04000000)) hr = UrlEscapeW(tmp, out, size, flags & 0x06041000);
    else hr = shu_copy(out, size, tmp, n);
    free(tmp);
    return hr;
}

// ---- Registry and shell associations
u32 WIN(SHDeleteKeyW, 0) SHDeleteKeyW(uintptr_t root, const u16 *name) {
    u32 status = RegDeleteTreeW(root, name);
    if (status || !name || !*name) return status;
    status = RegDeleteKeyW(root, name);
    return status == 2 ? 0 : status; // RegDeleteTree already removed the key
}
__attribute__((noinline)) static u32 class_value(const u16 *key, const u16 *tail, const u16 *value, u16 *out, u32 units) {
    u16 path[400];
    u32 n = 0;
    for (const u16 *p = key; *p && n < 399; ++p) path[n++] = *p;
    for (const u16 *p = tail; *p && n < 399; ++p) path[n++] = *p;
    path[n] = 0;
    u32 bytes = units * 2;
    return RegGetValueW(0xffffffff80000000u, path, value, 0x6, NULL, out, &bytes); // REG_SZ or REG_EXPAND_SZ
}
static int program(const u16 *command, u16 *out, u32 cap) {
    u32 n = 0;
    int quoted = *command == '"';
    for (command += quoted; *command && (quoted ? *command != '"' : *command != ' ') && n + 1 < cap; ++command) out[n++] = *command;
    out[n] = 0;
    return n != 0;
}
u32 WIN(AssocQueryStringW, 0) AssocQueryStringW(u32 flags, u32 what, const u16 *assoc, const u16 *verb, u16 *out, u32 *size) {
    enum { NO_ASSOCIATION = 0x80070483u };
    u16 id[260], tail[300], text[1040];
    (void)flags;
    if (!assoc || !size) return BAD_ARG;
    if (assoc[0] != '.' || class_value(assoc, L"", NULL, id, 260) || !*id) {
        u32 n = shu_length(assoc);
        if (n >= 260) return BAD_ARG;
        __builtin_memcpy(id, assoc, (n + 1) * 2);
    }
    u32 status = 1;
    switch (what) {
    case 1: case 2: { // ASSOCSTR_COMMAND, ASSOCSTR_EXECUTABLE
        u32 n = 0;
        u16 fallback[64];
        if (!verb && (class_value(id, L"\\shell", NULL, fallback, 64) || !*fallback)) verb = L"open";
        else if (!verb) verb = fallback;
        for (const u16 *p = L"\\shell\\"; *p; ++p) tail[n++] = *p;
        for (const u16 *p = verb; *p && n < 280; ++p) tail[n++] = *p;
        for (const u16 *p = L"\\command"; *p; ++p) tail[n++] = *p;
        tail[n] = 0;
        status = class_value(id, tail, NULL, text, 1040);
        if (!status && what == 2) status = !program(text, text, 1040); // shortens in place
        break;
    }
    case 3: status = class_value(id, L"", NULL, text, 1040); break; // ASSOCSTR_FRIENDLYDOCNAME
    case 14: status = class_value(assoc, L"", L"Content Type", text, 1040); break;
    case 15: status = class_value(id, L"\\DefaultIcon", NULL, text, 1040); break;
    case 20: // ASSOCSTR_PROGID
        status = assoc[0] == '.' ? class_value(assoc, L"", NULL, text, 1040) : 1;
        break;
    }
    if (status) return NO_ASSOCIATION;
    u32 n = shu_length(text) + 1;
    if (!out) { *size = n; return FALSE_RESULT; }
    if (*size < n) { *size = n; return SHU_SMALL; }
    __builtin_memcpy(out, text, n * 2);
    *size = n;
    return 0;
}

// ---- COM helpers
static u32 call_release(void *o) { return ((u32 (*)(void *))(*(void ***)o)[2])(o); }
static u32 call_add(void *o) { return ((u32 (*)(void *))(*(void ***)o)[1])(o); }
static u32 query(void *o, const void *id, void **out) { return ((u32 (*)(void *, const void *, void **))(*(void ***)o)[0])(o, id, out); }
typedef struct { u32 a; u16 b, c; uint8_t d[8]; } Guid64;
u32 WIN(IUnknown_QueryService, 0) IUnknown_QueryService(void *object, const Guid64 *service, const Guid64 *id, void **out) {
    static const Guid64 provider = {0x6d5140c1, 0x7436, 0x11ce, {0x80, 0x34, 0, 0xaa, 0, 0x60, 9, 0xfa}};
    void *p = NULL;
    if (!out) return BAD_ARG;
    *out = NULL;
    if (!object) return 0x80004005u;
    u32 hr = query(object, &provider, &p);
    if (hr & 0x80000000u) return hr;
    hr = ((u32 (*)(void *, const Guid64 *, const Guid64 *, void **))(*(void ***)p)[3])(p, service, id, out);
    call_release(p);
    return hr;
}
u32 WIN(ConnectToConnectionPoint, 0) ConnectToConnectionPoint(void *sink, const Guid64 *id, int connect, void *target, u32 *cookie, void **point) {
    static const Guid64 container = {0xb196b284, 0xbab4, 0x101a, {0xb6, 0x9c, 0, 0xaa, 0, 0x34, 0x1d, 7}};
    void *c = NULL, *p = NULL;
    if (point) *point = NULL;
    if (!target || !cookie || (connect && !sink)) return 0x80004005u;
    u32 hr = query(target, &container, &c);
    if (hr & 0x80000000u) return hr;
    hr = ((u32 (*)(void *, const Guid64 *, void **))(*(void ***)c)[4])(c, id, &p); // FindConnectionPoint
    if (!(hr & 0x80000000u)) {
        if (connect) hr = ((u32 (*)(void *, void *, u32 *))(*(void ***)p)[5])(p, sink, cookie);
        else if (!((hr = ((u32 (*)(void *, u32))(*(void ***)p)[6])(p, *cookie)) & 0x80000000u)) *cookie = 0;
        if (!(hr & 0x80000000u) && point) *point = p;
        else call_release(p);
    }
    call_release(c);
    return hr;
}

// A thread reference keeps the creating thread alive while others use it.
static u32 thread_slot(void) {
    static u32 slot; // index plus one
    u32 v = __atomic_load_n(&slot, __ATOMIC_ACQUIRE);
    if (!v) {
        u32 fresh = FlsAlloc(NULL);
        if (fresh == UINT32_MAX) return UINT32_MAX;
        if (__atomic_compare_exchange_n(&slot, &v, fresh + 1, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) v = fresh + 1;
    }
    return v - 1;
}
u32 WIN(SHSetThreadRef, 0) SHSetThreadRef(void *object) {
    u32 slot = thread_slot();
    return slot != UINT32_MAX && FlsSetValue(slot, object) ? 0 : 0x80004005u;
}
u32 WIN(SHGetThreadRef, 0) SHGetThreadRef(void **out) {
    if (!out) return BAD_ARG;
    u32 slot = thread_slot();
    *out = slot == UINT32_MAX ? NULL : FlsGetValue(slot);
    if (!*out) return 0x80004002u;
    call_add(*out);
    return 0;
}
typedef struct { void **methods; int32_t *count; } ThreadRef;
static u32 ref_query(ThreadRef *r, const Guid64 *id, void **out) {
    if (!out) return 0x80004003u;
    if (id->a || id->b || id->c || id->d[0] != 0xc0 || id->d[7] != 0x46) { *out = NULL; return 0x80004002u; }
    __atomic_add_fetch(r->count, 1, __ATOMIC_ACQ_REL);
    *out = r;
    return 0;
}
static u32 ref_add(ThreadRef *r) { return (u32)__atomic_add_fetch(r->count, 1, __ATOMIC_ACQ_REL); }
static u32 ref_release(ThreadRef *r) {
    // The counter belongs to the caller, which polls it until it is zero.
    int32_t left = __atomic_sub_fetch(r->count, 1, __ATOMIC_ACQ_REL);
    if (!left) free(r);
    return (u32)left;
}
u32 WIN(SHCreateThreadRef, 0) SHCreateThreadRef(int32_t *count, void **out) {
    static void *methods[] = {(void *)ref_query, (void *)ref_add, (void *)ref_release};
    if (!count || !out) return BAD_ARG;
    ThreadRef *r = malloc(sizeof *r);
    if (!(*out = r)) return SHU_NOMEM;
    *r = (ThreadRef){methods, count};
    *count = 1;
    return 0;
}
#include "shell_drop64.h"

// ---- Exports without a public name: ordinals 14 and 172
int GetUserDefaultLocaleName(u16 *, int);
// The languages for HTTP requests: the user's own list, else the language
// of the user's regional settings. `units` counts the terminator on entry.
u32 WIN(SHGetAcceptLanguagesW, 0) SHGetAcceptLanguagesW(u16 *out, u32 *units) {
    if (!out || !units || !*units) return 0x80004005u;
    u16 value[256];
    u32 bytes = sizeof value, n = 0;
    if (RegGetValueW(0xffffffff80000001u, L"Software\\Microsoft\\Internet Explorer\\International", L"AcceptLanguage",
                     2, NULL, value, &bytes) || !*value) {
        if (!GetUserDefaultLocaleName(value, 256)) return 0x80004005u;
    }
    while (value[n]) ++n;
    if (n >= *units) {
        *units = 0;
        return SMALL;
    }
    for (u32 i = 0; i <= n; ++i) out[i] = value[i];
    *units = n;
    return 0;
}

// The window of an object that implements IOleWindow.
u32 WIN(IUnknown_GetWindow, 0) IUnknown_GetWindow(void *object, uintptr_t *window) {
    static const u32 ole_window[4] = {0x114, 0, 0xc0, 0x46000000};
    typedef u32 (*Method)(void *, ...);
    void *site = NULL;
    if (window) *window = 0;
    if (!object || !window) return 0x80004005u;
    u32 status = (*(Method **)object)[0](object, ole_window, &site);
    if (status >> 31) return status;
    status = (*(Method **)site)[3](site, window);
    (*(Method **)site)[2](site);
    return status;
}
