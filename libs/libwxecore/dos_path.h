// SPDX-License-Identifier: MIT
// Shared SHLWAPI path helpers. Operate on DOS strings before translation
// to the native filesystem, without probing or opening the target.
#ifdef _M_IX86
#define DOS_PATH(name, bytes) WIN(name, bytes)
#else
#define DOS_PATH(name, bytes) EXPORT
#endif

DOS_PATH(PathBuildRootW, 8) uint16_t *PathBuildRootW(uint16_t *root, int drive) {
    if (root && (unsigned)drive < 26) {
        root[0] = 'A' + drive;
        root[1] = ':';
        root[2] = '\\';
        root[3] = 0;
    }
    return root;
}

int DOS_PATH(PathGetDriveNumberW, 4) PathGetDriveNumberW(const uint16_t *path) {
    // A verbatim DOS path still names a drive. UNC shares and volume
    // GUIDs have no letter and fail the same check as ordinary UNC paths.
    if (path && path[0] == '\\' && path[1] == '\\' && path[2] == '?' && path[3] == '\\')
        path += 4;
    if (!path || !*path || path[1] != ':')
        return -1;
    unsigned drive = (*path | 32u) - 'a';
    return drive < 26 ? (int)drive : -1;
}

int DOS_PATH(PathIsRelativeW, 4) PathIsRelativeW(const uint16_t *path) {
    return !path || !*path || (*path != '\\' && path[1] != ':');
}

int DOS_PATH(PathIsUNCW, 4) PathIsUNCW(const uint16_t *path) {
    return path && path[0] == '\\' && path[1] == '\\';
}

extern uint16_t wxe_uppercase(uint16_t);

// Retry from the most recent star. This avoids recursive branching over
// every possible partition of a long path between multiple wildcards.
static int path_pattern(const uint16_t *text, const uint16_t *p, const uint16_t *end) {
    if (end - p == 3 && p[0] == '*' && p[1] == '.' && p[2] == '*')
        return 1;
    const uint16_t *star = NULL, *retry = NULL;
    while (*text) {
        if (p < end && *p == '*') {
            star = ++p;
            retry = text;
        } else if (p < end && (*p == '?' || wxe_uppercase(*p) == wxe_uppercase(*text))) {
            ++p;
            ++text;
        } else if (star) {
            p = star;
            text = ++retry;
        } else return 0;
    }
    while (p < end && *p == '*') ++p;
    return p == end;
}

int DOS_PATH(PathMatchSpecW, 8) PathMatchSpecW(const uint16_t *path, const uint16_t *spec) {
    if (!path || !spec) return 0;
    for (;;) {
        while (*spec == ' ') ++spec;
        const uint16_t *end = spec;
        while (*end && *end != ';') ++end;
        if (path_pattern(path, spec, end)) return 1;
        if (!*end) return 0;
        spec = end + 1;
    }
}

// Compare whole DOS components while preserving the original spelling.
// Two UNC introducers alone do not identify a common server.
int DOS_PATH(PathCommonPrefixW, 12)
PathCommonPrefixW(const uint16_t *a, const uint16_t *b, uint16_t *out) {
    unsigned length = 0;
    if (a && b && PathIsUNCW(a) == PathIsUNCW(b)) {
        unsigned start = PathIsUNCW(a) ? 2 : 0;
        for (unsigned i = start; i < 260; ++i) {
            uint16_t x = a[i], y = b[i];
            if (i > start && (!x || x == '\\') && (!y || y == '\\'))
                length = i;
            if (!x || !y || wxe_uppercase(x) != wxe_uppercase(y))
                break;
            if (i == 2 && x == '\\' && a[1] == ':' && PathGetDriveNumberW(a) >= 0)
                length = 3;
        }
    }
    if (out) {
        for (unsigned i = 0; i < length; ++i)
            out[i] = a[i];
        out[length] = 0;
    }
    return (int)length;
}

int DOS_PATH(PathIsNetworkPathW, 4) PathIsNetworkPathW(const uint16_t *path) {
    // WXE currently exposes local drive letters. The extended namespace
    // can address either a local volume or an explicit UNC share.
    if (!PathIsUNCW(path))
        return 0;
    path += 2;
    if ((*path == '?' || *path == '.') && path[1] == '\\') {
        path += 2;
        if ((path[0] | 32) != 'u' || (path[1] | 32) != 'n' ||
            (path[2] | 32) != 'c' || path[3] != '\\')
            return 0;
        path += 4;
    }
    return *path != 0 && *path != '\\';
}

DOS_PATH(PathGetArgsW, 4) const uint16_t *PathGetArgsW(const uint16_t *path) {
    if (!path)
        return NULL;
    int quotes = 0;
    for (; *path; ++path) {
        if (*path == '"')
            quotes ^= 1;
        if (!quotes && *path == ' ')
            return path + 1;
    }
    return path;
}

uint32_t DOS_PATH(PathGetCharTypeW, 4) PathGetCharTypeW(uint16_t c) {
    enum { LONG = 1, SHORT = 2, WILD = 4, SEPARATOR = 8 };
    if (c < 32 || c == '"' || c == '<' || c == '>' || c == '|')
        return 0;
    if (c == ':' || c == '\\' || c == '/')
        return SEPARATOR;
    if (c == '*' || c == '?')
        return WILD;
    if (c >= 128 || (c >= '0' && c <= '9') || ((c | 32) >= 'a' && (c | 32) <= 'z'))
        return LONG | SHORT;
    for (const char *allowed = "!#$%&'()-@^_`{}~"; *allowed; ++allowed)
        if (c == *allowed)
            return LONG | SHORT;
    return LONG;
}

// Legacy SHLWAPI functions take caller-provided MAX_PATH buffers. Build
// into a temporary buffer before writing so that input and output may alias.
enum { PATH_CAP = 260 };

static int separator(uint16_t c) { return c == '\\' || c == '/'; }

DOS_PATH(PathFindFileNameW, 4) uint16_t *PathFindFileNameW(const uint16_t *path) {
    const uint16_t *leaf = path;
    for (; path && *path; ++path)
        if ((separator(*path) || *path == ':') && path[1] && !separator(path[1]))
            leaf = path + 1;
    return (uint16_t *)leaf;
}

void DOS_PATH(PathStripPathW, 4) PathStripPathW(uint16_t *path) {
    const uint16_t *leaf = PathFindFileNameW(path);
    if (leaf && leaf != path)
        while ((*path++ = *leaf++)) {}
}

void DOS_PATH(PathRemoveArgsW, 4) PathRemoveArgsW(uint16_t *path) {
    const uint16_t *args = PathGetArgsW(path);
    if (args && args > path && args[-1] == ' ')
        path[args - path - 1] = 0;
}

void DOS_PATH(PathQuoteSpacesW, 4) PathQuoteSpacesW(uint16_t *path) {
    if (!path || *path == '"')
        return;
    unsigned n = 0, quote = 0;
    for (; n < PATH_CAP && path[n]; ++n)
        quote |= path[n] == ' ';
    if (!quote || n + 2 >= PATH_CAP)
        return;
    path[n + 2] = 0;
    path[n + 1] = '"';
    while (n) {
        path[n] = path[n - 1];
        --n;
    }
    path[0] = '"';
}

// Return the length of the immutable root, including both server and share
// for UNC paths. A drive-relative prefix ("C:") is not a rooted path.
static unsigned root_length(const uint16_t *s) {
    if (!s || !*s)
        return 0;
    if (!separator(s[0]))
        return s[1] == ':' && separator(s[2]) && PathGetDriveNumberW(s) >= 0 ? 3 : 0;
    if (!separator(s[1]))
        return 1;
    unsigned i = 2;
    while (s[i] && !separator(s[i]))
        ++i;
    if (s[i])
        ++i;
    while (s[i] && !separator(s[i]))
        ++i;
    return i;
}

int DOS_PATH(PathIsRootW, 4) PathIsRootW(const uint16_t *path) {
    unsigned root = root_length(path);
    return root && !path[root];
}
int DOS_PATH(PathStripToRootW, 4) PathStripToRootW(uint16_t *path) {
    unsigned root = root_length(path);
    if (!root)
        return 0;
    path[root] = 0;
    return 1;
}

int DOS_PATH(PathRemoveFileSpecW, 4) PathRemoveFileSpecW(uint16_t *path) {
    if (!path || !*path)
        return 0;
    unsigned root = root_length(path);
    if (!root && path[1] == ':')
        root = 2;
    unsigned cut = root;
    for (unsigned i = root; path[i]; ++i)
        if (separator(path[i]))
            cut = i;
    if (!path[cut])
        return 0;
    path[cut] = 0;
    return 1;
}

int DOS_PATH(PathCanonicalizeW, 8) PathCanonicalizeW(uint16_t *out, const uint16_t *src) {
    if (!out || !src)
        return 0;
    uint16_t result[PATH_CAP];
    unsigned root = root_length(src), n = 0;
    if (root >= PATH_CAP)
        return 0;
    while (n < root) {
        result[n] = separator(src[n]) ? '\\' : src[n];
        ++n;
    }
    const uint16_t *p = src + root;
    while (*p) {
        if (separator(*p)) {
            ++p;
            continue;
        }
        const uint16_t *start = p;
        while (*p && !separator(*p))
            ++p;
        if (p - start == 1 && start[0] == '.')
            continue;
        if (p - start == 2 && start[0] == '.' && start[1] == '.') {
            while (n > root && !separator(result[n - 1]))
                --n;
            if (n > root)
                --n;
            continue;
        }
        if (n && !separator(result[n - 1]) && n < PATH_CAP - 1)
            result[n++] = '\\';
        while (start != p) {
            if (n == PATH_CAP - 1)
                return 0;
            result[n++] = *start++;
        }
    }
    if (!n || (p > src && separator(p[-1]) && !separator(result[n - 1])) ||
        (n == 2 && result[1] == ':')) {
        if (n == PATH_CAP - 1)
            return 0;
        result[n++] = '\\';
    }
    for (unsigned i = 0; i < n; ++i)
        out[i] = result[i];
    out[n] = 0;
    return 1;
}

DOS_PATH(PathCombineW, 12) uint16_t *PathCombineW(uint16_t *out, const uint16_t *dir, const uint16_t *file) {
    if (!out || (!dir && !file))
        return NULL;
    if (!file || !*file)
        return dir && PathCanonicalizeW(out, dir) ? out : NULL;
    if (!dir || !*dir || PathIsUNCW(file) || file[1] == ':')
        return PathCanonicalizeW(out, file) ? out : NULL;
    uint16_t both[PATH_CAP * 2];
    unsigned n = 0;
    unsigned limit = separator(*file) ? root_length(dir) : PATH_CAP;
    while (n < limit && dir[n]) {
        if (n >= PATH_CAP - 1)
            return NULL;
        both[n] = dir[n];
        ++n;
    }
    if (n && !separator(both[n - 1]))
        both[n++] = '\\';
    if (n && separator(*file))
        ++file;
    while (*file) {
        if (n >= PATH_CAP * 2 - 1)
            return NULL;
        both[n++] = *file++;
    }
    both[n] = 0;
    return PathCanonicalizeW(out, both) ? out : NULL;
}

int DOS_PATH(PathAppendW, 8) PathAppendW(uint16_t *path, const uint16_t *part) {
    if (!path || !part)
        return 0;
    if (!PathIsUNCW(part))
        while (separator(*part))
            ++part;
    return PathCombineW(path, path, part) != NULL;
}

DOS_PATH(PathFindExtensionW, 4) uint16_t *PathFindExtensionW(const uint16_t *path) {
    if (!path)
        return NULL;
    const uint16_t *dot = NULL;
    while (*path) {
        if (*path == '\\' || *path == ' ')
            dot = NULL;
        else if (*path == '.')
            dot = path;
        ++path;
    }
    return (uint16_t *)(dot ? dot : path);
}
DOS_PATH(PathFindExtensionA, 4) char *PathFindExtensionA(const char *path) {
    if (!path)
        return NULL;
    const char *dot = NULL;
    for (; *path; ++path)
        if (*path == '\\' || *path == ' ')
            dot = NULL;
        else if (*path == '.')
            dot = path;
    return (char *)(dot ? dot : path);
}
void DOS_PATH(PathRemoveExtensionW, 4) PathRemoveExtensionW(uint16_t *path) {
    uint16_t *dot = PathFindExtensionW(path);
    if (dot && *dot)
        *dot = 0;
}

static int url_hex_digit(unsigned char c) {
    if (c >= '0' && c <= '9')
        return c - '0';
    c |= 0x20;
    return c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
}

// Decode percent triplets once. The write cursor never passes the read
// cursor, including when malformed escapes are left as literal text.
uint32_t DOS_PATH(UrlUnescapeA, 16)
UrlUnescapeA(char *url, char *out, uint32_t *length, uint32_t flags) {
    int inplace = (flags & 0x00100000) != 0;
    if (!url || (!inplace && (!out || !length)))
        return 0x80070057;
    // Byte escapes only. UTF-8 conversion into a destination code page
    // is a separate operation and must not silently return mojibake.
    if (flags & ~0x02500000u)
        return 0x80070057;
    if (inplace)
        out = url;
    uint32_t capacity = inplace ? UINT32_MAX : *length;
    uint32_t used = 0;
    int extra = 0;
    while (*url) {
        unsigned char c = *url++;
        if ((flags & 0x02000000) && (c == '?' || c == '#'))
            extra = 1;
        if (!extra && c == '%' && url[0] && url[1]) {
            int hi = url_hex_digit(url[0]), lo = url_hex_digit(url[1]);
            if (hi >= 0 && lo >= 0 && (!(flags & 0x00400000) || hi >= 8)) {
                c = (hi << 4) | lo;
                url += 2;
            }
        }
        if (used == UINT32_MAX - 1)
            return 0x80070057;
        if (used < capacity)
            out[used] = c;
        ++used;
    }
    if (used >= capacity) {
        *length = used + 1;
        return 0x80004003;
    }
    out[used] = 0;
    if (!inplace)
        *length = used;
    return 0;
}

#include "dos_path_narrow.h"
#undef DOS_PATH
