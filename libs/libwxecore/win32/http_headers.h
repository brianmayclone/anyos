// SPDX-License-Identifier: MIT
// Header blocks and URLs of the WinHTTP objects in http.c.
static int same(const char *field, const char *s, size_t n) {
    for (size_t i = 0; i < n; i++) {
        unsigned a = (unsigned char)field[i], b = (unsigned char)s[i];
        if (!a)
            return 0;
        if (a >= 'A' && a <= 'Z')
            a += 32;
        if (b >= 'A' && b <= 'Z')
            b += 32;
        if (a != b)
            return 0;
    }
    return !field[n];
}
static const char *header(const char *raw, const char *key, u32 index, u32 *len) {
    const char *s = raw;
    while (s && *s) {
        const char *start = s, *colon = NULL;
        while (*s && *s != '\r') {
            if (*s == ':' && !colon)
                colon = s;
            s++;
        }
        const char *stop = s;
        if (colon && same(key, start, (size_t)(colon - start)) && !index--) {
            start = colon + 1;
            while (start < stop && (*start == ' ' || *start == '\t'))
                start++;
            while (stop > start && (stop[-1] == ' ' || stop[-1] == '\t'))
                stop--;
            *len = (u32)(stop - start);
            return start;
        }
        if (!*s || !s[1])
            break;
        s += 2;
    }
    return NULL;
}
// Drop every field of that name from a block of complete lines.
static int discard(char *block, const char *key) {
    int found = 0;
    char *out = block;
    for (const char *s = block; s && *s;) {
        const char *start = s, *colon = NULL;
        while (*s && !(s[0] == '\r' && s[1] == '\n')) {
            if (*s == ':' && !colon)
                colon = s;
            s++;
        }
        if (*s)
            s += 2;
        if (colon && same(key, start, (size_t)(colon - start)))
            found = 1;
        else
            while (start < s)
                *out++ = *start++;
    }
    if (out)
        *out = 0;
    return found;
}
enum { ADD_NEW = 0x10000000, ADD = 0x20000000, COMMA = 0x40000000, SEMICOLON = 0x01000000 };
#define REPLACE 0x80000000u
static int amend(Http *p, char *line, u32 flags) {
    if (!(flags & ~(u32)ADD))
        return append(p, NULL, line);
    size_t n = 0;
    while (line[n] && line[n] != ':')
        n++;
    if (!n || !line[n])
        return 87;
    line[n] = 0;
    const char *value = line + n + 1;
    while (*value == ' ' || *value == '\t')
        value++;
    u32 count = 0;
    const char *old = header(p->headers, line, 0, &count);
    int e = 0;
    if (old && (flags & ADD_NEW))
        return 12155; // ERROR_WINHTTP_HEADER_ALREADY_EXISTS
    // Only a replacement needs a field that is there. Joining begins a new one.
    if (!old && !(flags & (ADD | ADD_NEW | COMMA | SEMICOLON)))
        return 12150;
    size_t size = n + length(value) + count + 8;
    char *text = malloc(size);
    if (!text)
        return 8;
    __builtin_memcpy(text, line, n);
    text[n++] = ':';
    text[n++] = ' ';
    if (old && (flags & (COMMA | SEMICOLON))) {
        __builtin_memcpy(text + n, old, count);
        n += count;
        text[n++] = (flags & COMMA) ? ',' : ';';
        text[n++] = ' ';
    }
    __builtin_memcpy(text + n, value, length(value) + 1);
    if (old)
        discard(p->headers, line);
    // REPLACE with an empty value only removes the field.
    if (*value)
        e = append(p, NULL, text);
    free(text);
    return e;
}
int WIN(WinHttpAddRequestHeaders, 16) WinHttpAddRequestHeaders(Handle h, const u16 *s, u32 n, u32 flags) {
    if (flags & ~(REPLACE | ADD_NEW | ADD | COMMA | SEMICOLON) || !s)
        return fail(87);
    Http *p = get(h, REQUEST);
    if (!p)
        return 0;
    if (p->pending || (p->sent && !p->received))
        return finish(p, 12019);
    char *text = ascii(s, n, MAX_HEADERS, 1);
    int e = text && *text ? 0 : 87;
    for (char *line = text; !e && *line;) {
        // The list may begin with a line break.
        if (*line == '\r' || *line == '\n') {
            line++;
            continue;
        }
        char *stop = line;
        while (*stop && *stop != '\r' && *stop != '\n')
            stop++;
        char *next = stop;
        while (*next == '\r' || *next == '\n')
            next++;
        *stop = 0;
        e = amend(p, line, flags);
        line = next;
    }
    free(text);
    return finish(p, e);
}
static char *request_url(const Http *p) {
    int secure = (p->flags & 0x800000) != 0;
    u32 port = p->port ? p->port : secure ? 443 : 80;
    size_t a = length(p->host), b = length(p->path);
    char *url = malloc(a + b + 16), *out = url;
    if (!url)
        return NULL;
    for (const char *s = secure ? "https://" : "http://"; *s;)
        *out++ = *s++;
    __builtin_memcpy(out, p->host, a);
    out += a;
    if (port != (secure ? 443u : 80u)) {
        *out++ = ':';
        for (u32 unit = 10000, seen = 0; unit; unit /= 10)
            if (seen || port / unit || unit == 1) {
                *out++ = (char)('0' + port / unit % 10);
                seen = 1;
            }
    }
    __builtin_memcpy(out, p->path, b + 1);
    return url;
}
// Point the request at the target of a Location field. RFC 3986 section 5:
// absolute, network-path, absolute-path, query-only and relative references.
static u32 locate(Http *p, const char *s, u32 n) {
    for (u32 i = 0; i < n; i++)
        if (s[i] == '#')
            n = i;
    int secure = (p->flags & 0x800000) != 0, absolute = 0;
    if (n > 8 && same("https://", s, 8)) {
        secure = absolute = 1;
        s += 8;
        n -= 8;
    } else if (n > 7 && same("http://", s, 7)) {
        secure = 0;
        absolute = 1;
        s += 7;
        n -= 7;
    } else if (n > 2 && s[0] == '/' && s[1] == '/') {
        absolute = 1;
        s += 2;
        n -= 2;
    } else {
        for (u32 i = 0; i < n && s[i] != '/' && s[i] != '?'; i++)
            if (s[i] == ':')
                return 12006; // Another scheme.
    }
    char *host = NULL;
    u32 port = p->port;
    if (absolute) {
        u32 i = 0, stop;
        while (i < n && s[i] != '/' && s[i] != '?') {
            if (s[i] == '@' || s[i] == '[')
                return 12005;
            i++;
        }
        for (stop = 0; stop < i && s[stop] != ':';)
            stop++;
        port = secure ? 443 : 80;
        if (stop + 1 < i) {
            port = 0;
            for (u32 k = stop + 1; k < i; k++) {
                u32 digit = (u32)s[k] - '0';
                if (digit > 9 || (port = port * 10 + digit) > 65535)
                    return 12005;
            }
        }
        if (!stop || stop > 253 || !port)
            return 12005;
        if (!(host = malloc(stop + 1)))
            return 8;
        __builtin_memcpy(host, s, stop);
        s += i;
        n -= i;
    }
    u32 keep = 0;
    if (!absolute && n && s[0] != '/')
        for (u32 i = 0; p->path[i] && p->path[i] != '?'; i++)
            if (s[0] == '?' || p->path[i] == '/')
                keep = i + 1;
    int slash = absolute && (!n || s[0] == '?');
    char *path = malloc(keep + n + 2);
    if (!path) {
        free(host);
        return 8;
    }
    __builtin_memcpy(path, p->path, keep);
    if (slash)
        path[keep++] = '/';
    __builtin_memcpy(path + keep, s, n);
    path[keep + n] = 0;
    if (host) {
        // Credentials belong to the first host only.
        if (!same(p->host, host, length(host)) || port != (p->port ? p->port : secure ? 443u : 80u)) {
            discard(p->headers, "Authorization");
            discard(p->headers, "Cookie");
            free(p->authorization);
            p->authorization = NULL;
        }
        discard(p->headers, "Host");
        free(p->host);
        p->host = host;
        p->port = (u16)port;
        p->flags = (p->flags & ~0x800000u) | (secure ? 0x800000u : 0);
    }
    if (n || absolute) {
        free(p->path);
        p->path = path;
    } else
        free(path);
    return 0;
}
