// SPDX-License-Identifier: MIT
// PE32 SHLWAPI string operations. These APIs never access the VFS.
#pragma once

static int shu_alpha(u16 c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z');
}

// SHLWAPI reserves a single letter before a colon for drive-relative paths.
static u32 shu_protocol(const u16 *s) {
    if (!s) return 0;
    for (u32 n = 0; n < 32768; ++n) {
        u16 c = s[n];
        if (c == ':') return n > 1 ? n : 0;
        if (!(shu_alpha(c) || (c >= '0' && c <= '9') || c == '+' || c == '-' || c == '.'))
            return 0;
    }
    return 0;
}

static int shu_file(const u16 *s) {
    return (s[0] | 32) == 'f' && (s[1] | 32) == 'i' && (s[2] | 32) == 'l' &&
           (s[3] | 32) == 'e' && s[4] == ':';
}

int WIN(PathIsURLW, 4) PathIsURLW(const u16 *s) {
    return shu_protocol(s) != 0;
}

// Accept the request although no completion list appears yet. It only assists
// typing, and setup programs give up when enabling it fails.
int __stdcall IsWindow(uintptr_t);
u32 WIN(SHAutoComplete, 8) SHAutoComplete(uintptr_t edit, u32 flags) {
    (void)flags;
    return IsWindow(edit) ? 0 : 0x80070057u;
}

const u16 *WIN(UrlGetLocationW, 4) UrlGetLocationW(const u16 *s) {
    u32 scheme = shu_protocol(s);
    if (!scheme || shu_file(s)) return NULL;
    for (s += scheme + 1; *s; ++s)
        if (*s == '#') return s;
    return NULL;
}

enum { SHU_INVALID = 0x80070057u, SHU_SMALL = 0x80004003u, SHU_NOMEM = 0x8007000eu };

static int shu_hex(u16 c) {
    if (c >= '0' && c <= '9') return c - '0';
    c |= 32;
    return c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
}

static u32 shu_length(const u16 *s) {
    for (u32 n = 0; n < 32768; ++n)
        if (!s[n]) return n;
    return UINT32_MAX;
}

// Write only complete results. Capacities include the trailing NUL, whereas
// successful return lengths omit it. The source may alias the destination.
static u32 shu_copy(u16 *out, u32 *capacity, const u16 *text, u32 units) {
    if (*capacity <= units) {
        *capacity = units + 1;
        return SHU_SMALL;
    }
    for (u32 i = 0; i < units; ++i) out[i] = text[i];
    out[units] = 0;
    *capacity = units;
    return 0;
}

u32 WIN(UrlUnescapeW, 16) UrlUnescapeW(u16 *url, u16 *out, u32 *size, u32 flags) {
    const int inplace = !!(flags & 0x00100000u);
    if (!url || (flags & ~0x02100000u) || (!inplace && (!out || !size))) return SHU_INVALID;
    if (inplace) out = url;
    u32 cap = inplace ? UINT32_MAX : *size;
    u32 used = 0;
    int literal = 0;
    while (*url) {
        u16 c = *url++;
        if ((flags & 0x02000000u) && (c == '?' || c == '#')) literal = 1;
        if (c == '%' && !literal && url[0] && url[1]) {
            int high = shu_hex(url[0]), low = shu_hex(url[1]);
            if (high >= 0 && low >= 0) {
                c = (u16)(high * 16 + low);
                url += 2;
            }
        }
        if (used < cap) out[used] = c;
        ++used;
    }
    if (cap <= used) {
        *size = used + 1;
        return SHU_SMALL;
    }
    out[used] = 0;
    if (!inplace) *size = used;
    return 0;
}

static int shu_sep(u16 c) { return c == '/' || c == '\\'; }
static int shu_drive(const u16 *s) { return shu_alpha(*s) && (s[1] == ':' || s[1] == '|'); }

static int shu_escape(u16 c) {
    if (c <= 32 || (c >= 127 && c <= 255)) return 1;
    const char *punctuation = "%#&<>\"{}|^[]\x60";
    while (*punctuation)
        if (c == (u16)*punctuation++) return 1;
    return 0;
}

u32 WIN(UrlCreateFromPathW, 16) UrlCreateFromPathW(const u16 *path, u16 *out, u32 *size, u32 reserved) {
    if (!path || !out || !size || reserved) return SHU_INVALID;
    u32 n = shu_length(path);
    if (n == UINT32_MAX) return SHU_INVALID;
    if (shu_protocol(path)) {
        u32 hr = shu_copy(out, size, path, n);
        return hr ? hr : 1; // S_FALSE, already a URL
    }
    u16 *tmp = malloc((9 + 3 * n) * sizeof(u16));
    if (!tmp) return SHU_NOMEM;
    u32 used = 0, skip = 0;
    while (shu_sep(path[skip])) ++skip;
    const char *prefix = skip == 2 ? "file://" : (skip || shu_drive(path)) ? "file:///" : "file:";
    while (*prefix) tmp[used++] = *prefix++;
    static const char digits[] = "0123456789ABCDEF";
    int query = 0;
    for (u32 i = skip; i < n; ++i) {
        u16 c = path[i];
        if (c == '?') query = 1;
        if (!query && shu_escape(c)) {
            tmp[used++] = '%';
            tmp[used++] = digits[c >> 4];
            tmp[used++] = digits[c & 15];
        } else {
            tmp[used++] = !query && c == '\\' ? '/' : c;
        }
    }
    u32 hr = shu_copy(out, size, tmp, used);
    free(tmp);
    return hr;
}

static int shu_local(const u16 *s) {
    const char *host = "localhost";
    while (*host)
        if ((*s++ | 32) != *host++) return 0;
    return shu_sep(*s);
}

u32 WIN(PathCreateFromUrlW, 16) PathCreateFromUrlW(const u16 *url, u16 *out, u32 *size, u32 reserved) {
    if (!url || !out || !size || !*size || reserved || !shu_file(url)) return SHU_INVALID;
    u32 n = shu_length(url);
    if (n == UINT32_MAX) return SHU_INVALID;
    u16 *tmp = malloc((n + 1) * sizeof(u16));
    if (!tmp) return SHU_NOMEM;
    const u16 *p = url + 5;
    u32 count = 0;
    while (shu_sep(p[count])) ++count;
    p += count;
    int decode = 1;
    u32 used = 0;
    if (count == 1 || count == 3) {
        if (!shu_drive(p)) tmp[used++] = '\\';
    } else if (count == 2 && shu_local(p)) {
        p += 10;
    } else if (count >= 2) {
        // file://C:/ and file:////server are already unescaped DOS forms.
        decode = count != 4 && !(count == 2 && shu_drive(p));
        if (count > 4 || !shu_drive(p)) {
            tmp[used++] = '\\';
            tmp[used++] = '\\';
        }
    }
    while (*p) {
        tmp[used++] = *p == '/' ? '\\' : *p;
        ++p;
    }
    tmp[used] = 0;
    if (shu_drive(tmp)) tmp[1] = ':';
    if (decode) {
        // Do this last: a literal slash is a separator, %2F is data.
        UrlUnescapeW(tmp, NULL, NULL, 0x00100000);
        used = shu_length(tmp);
    }
    u32 hr = shu_copy(out, size, tmp, used);
    free(tmp);
    return hr;
}

static int shu_starts(const u16 *s, const char *prefix) {
    while (*prefix) {
        u16 c = *s++;
        if (c >= 'A' && c <= 'Z') c += 32;
        if (c != (u16)*prefix++) return 0;
    }
    return 1;
}

// URLIS values from shlwapi.h. Scheme guessing is limited to DOS and
// common public host prefixes, without user-specific browser associations.
int WIN(UrlIsW, 8) UrlIsW(const u16 *s, u32 kind) {
    if (!s || !*s) return 0;
    switch (kind) {
    case 0: // URLIS_URL
        return PathIsURLW(s);
    case 1: // URLIS_OPAQUE
        return shu_starts(s, "mailto:") || shu_starts(s, "shell:") ||
               shu_starts(s, "javascript:") || shu_starts(s, "vbscript:") || shu_starts(s, "about:");
    case 2: // URLIS_NOHISTORY
        return shu_starts(s, "javascript:") || shu_starts(s, "vbscript:") || shu_starts(s, "mailto:");
    case 3: // URLIS_FILEURL
        return shu_file(s);
    case 4: // URLIS_APPLIABLE
        return PathIsURLW(s) || shu_drive(s) || (s[0] == '\\' && s[1] == '\\') ||
               shu_starts(s, "www.") || shu_starts(s, "ftp.");
    case 5: { // URLIS_DIRECTORY
        u32 n = shu_length(s);
        return n != UINT32_MAX && shu_sep(s[n - 1]);
    }
    case 6: // URLIS_HASQUERY
        for (; *s && *s != '#'; ++s)
            if (*s == '?') return 1;
        return 0;
    default:
        return 0;
    }
}

// Resolve "." and ".." in a hierarchical path of n units, in place.
static u32 shu_simplify(u16 *p, u32 n) {
    u32 out = 0, i = 0;
    while (i < n) {
        // At a segment start, p[out - 1] is a separator or out is zero.
        u32 end = i;
        while (end < n && p[end] != '/') ++end;
        int dots = end - i <= 2 && end > i && p[i] == '.' && p[end - 1] == '.' ? (int)(end - i) : 0;
        if (dots == 2 && out > 1) {
            --out;
            while (out && p[out - 1] != '/') --out;
        }
        if (!dots) while (i < end) p[out++] = p[i++];
        i = end;
        if (i < n) {
            if (!dots) p[out++] = '/';
            ++i;
        }
    }
    return out;
}
static u32 shu_find(const u16 *s, u32 from, const char *stops) {
    for (; s[from]; ++from)
        for (const char *c = stops; *c; ++c)
            if (s[from] == (u16)*c) return from;
    return from;
}
// End of "scheme://authority", or of "scheme:" without an authority.
static u32 shu_root(const u16 *s) {
    u32 at = shu_protocol(s) + 1;
    if (!shu_sep(s[at]) || !shu_sep(s[at + 1])) return at;
    return shu_find(s, at + 2, "/\\?#");
}
enum { SHU_NO_SIMPLIFY = 0x08000000, SHU_UNSAFE = 0x20000000, SHU_SPACES = 0x04000000, SHU_DECODE = 0x10000000 };

// Finish an absolute URL of n units in a buffer the caller frees.
static u32 shu_finish(u16 *url, u32 n, u16 *out, u32 *size, u32 flags) {
    u32 root = shu_root(url);
    int opaque = UrlIsW(url, 1);
    if (!opaque) {
        // Scheme and host ignore case. User information does not.
        u32 host = shu_protocol(url);
        for (u32 i = host; i < root; ++i)
            if (url[i] == '@') host = i;
        for (u32 i = 0; i < root; ++i)
            if ((i < shu_protocol(url) || i >= host) && url[i] >= 'A' && url[i] <= 'Z') url[i] += 32;
        u32 end = shu_find(url, root, "?#");
        for (u32 i = shu_protocol(url); i < end; ++i)
            if (url[i] == '\\') url[i] = '/';
        if (!(flags & SHU_NO_SIMPLIFY) && end > root && url[root] == '/') {
            u32 kept = root + 1 + shu_simplify(url + root + 1, end - root - 1);
            for (u32 i = end; i <= n; ++i) url[kept + i - end] = url[i];
            n -= end - kept;
        }
    }
    if (flags & SHU_DECODE) {
        UrlUnescapeW(url, NULL, NULL, 0x02100000);
        n = shu_length(url);
    }
    if (opaque || !(flags & (SHU_UNSAFE | SHU_SPACES))) return shu_copy(out, size, url, n);
    u16 *tmp = malloc((3 * n + 1) * sizeof(u16));
    if (!tmp) return SHU_NOMEM;
    static const char digits[] = "0123456789ABCDEF";
    u32 used = 0;
    int query = 0;
    for (u32 i = 0; i < n; ++i) {
        u16 c = url[i];
        if (c == '?' || c == '#') query = 1;
        int escape = c == ' ' || (!(flags & SHU_SPACES) && c != '%' && c != '#' && c != '&' && shu_escape(c));
        if (!query && i > root && escape) {
            tmp[used++] = '%';
            tmp[used++] = digits[(c >> 4) & 15];
            tmp[used++] = digits[c & 15];
        } else {
            tmp[used++] = c;
        }
    }
    u32 hr = shu_copy(out, size, tmp, used);
    free(tmp);
    return hr;
}
static int shu_dos(const u16 *s) { return shu_drive(s) || (s[0] == '\\' && s[1] == '\\'); }

#ifdef _M_IX86 // PE32+ has its own version in shlwapi64.c.
u32 WIN(UrlCanonicalizeW, 16) UrlCanonicalizeW(const u16 *url, u16 *out, u32 *size, u32 flags) {
    if (!url || !out || !size || !*size) return SHU_INVALID;
    while (*url && *url <= ' ') ++url;
    u32 n = shu_length(url);
    if (n == UINT32_MAX) return SHU_INVALID;
    while (n && url[n - 1] <= ' ') --n;
    u32 capacity = 3 * n + 10;
    u16 *tmp = malloc(capacity * sizeof(u16));
    if (!tmp) return SHU_NOMEM;
    for (u32 i = 0; i < n; ++i) tmp[i] = url[i];
    tmp[n] = 0;
    u32 hr = 0;
    if (shu_dos(tmp)) {
        // A DOS path becomes a file URL, escaped by its own rules.
        n = capacity;
        hr = UrlCreateFromPathW(url, tmp, &n, 0);
        flags &= ~(u32)(SHU_UNSAFE | SHU_SPACES);
    }
    if (!(hr >> 31)) hr = shu_protocol(tmp) ? shu_finish(tmp, n, out, size, flags) : shu_copy(out, size, tmp, n);
    free(tmp);
    return hr;
}
#else
__declspec(dllexport) u32 UrlCanonicalizeW(const u16 *, u16 *, u32 *, u32);
#endif

// RFC 3986 reference resolution against an absolute base.
u32 WIN(UrlCombineW, 20) UrlCombineW(const u16 *base, const u16 *relative, u16 *out, u32 *size, u32 flags) {
    if (!base || !relative || !out || !size) return SHU_INVALID;
    if (shu_protocol(relative) || shu_dos(relative)) return UrlCanonicalizeW(relative, out, size, flags);
    u32 b = shu_length(base), r = shu_length(relative);
    if (b == UINT32_MAX || r == UINT32_MAX) return SHU_INVALID;
    u32 capacity = 3 * b + 10;
    u16 *tmp = malloc((capacity + r + 2) * sizeof(u16));
    if (!tmp) return SHU_NOMEM;
    u32 n = capacity;
    u32 hr = UrlCanonicalizeW(base, tmp, &n, flags & SHU_NO_SIMPLIFY);
    if (hr >> 31 || !shu_protocol(tmp)) {
        free(tmp);
        return hr >> 31 ? hr : SHU_INVALID;
    }
    u32 root = shu_root(tmp);
    int slash = 0;
    if (shu_sep(relative[0]) && shu_sep(relative[1])) {
        n = shu_protocol(tmp) + 1;
    } else if (shu_sep(relative[0])) {
        n = root;
        // Keep the drive of a file URL.
        if (shu_file(tmp) && tmp[root] == '/' && shu_drive(tmp + root + 1)) n = root + 3;
    } else if (relative[0] == '?') {
        n = shu_find(tmp, root, "?#");
    } else if (relative[0] == '#' || !relative[0]) {
        n = shu_find(tmp, root, "#");
    } else {
        n = shu_find(tmp, root, "?#");
        while (n > root && tmp[n - 1] != '/') --n;
        slash = n == root;
    }
    if (slash) tmp[n++] = '/';
    for (u32 i = 0; i <= r; ++i) tmp[n + i] = relative[i];
    hr = shu_finish(tmp, n + r, out, size, flags);
    free(tmp);
    return hr;
}

#ifdef _M_IX86
u32 __stdcall SearchPathW(const u16 *, const u16 *, const u16 *, u32, u16 *, u16 **);
u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
int WIN(PathSearchAndQualifyW, 12) PathSearchAndQualifyW(const u16 *path, u16 *out, u32 cap) {
    if (!path || !out || !cap) return 0;
    u32 n = 0;
    if (!shu_find(path, 0, "/\\:") || path[shu_find(path, 0, "/\\:")] == 0)
        n = SearchPathW(NULL, path, NULL, cap, out, NULL);
    if (!n || n >= cap) n = GetFullPathNameW(path, cap, out, NULL);
    if (n && n < cap) return 1;
    *out = 0;
    return 0;
}

u16 *WIN(StrCpyW, 8) StrCpyW(u16 *out, const u16 *src) {
    if (out && src)
        for (u32 i = 0; (out[i] = src[i]) != 0; ++i) {}
    return out;
}
u16 *WIN(StrCatW, 8) StrCatW(u16 *out, const u16 *src) {
    if (out) StrCpyW(out + shu_find(out, 0, ""), src);
    return out;
}
int WIN(StrToIntW, 4) StrToIntW(const u16 *s) {
    if (!s) return 0;
    while (*s == ' ' || *s == '\t' || *s == '\n') ++s;
    int negative = *s == '-';
    if (*s == '-' || *s == '+') ++s;
    u32 value = 0;
    while (*s >= '0' && *s <= '9') value = value * 10 + (*s++ - '0');
    return (int)(negative ? 0u - value : value);
}
#endif
