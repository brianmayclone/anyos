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
