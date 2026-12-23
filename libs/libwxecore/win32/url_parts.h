// SPDX-License-Identifier: MIT
// Escaping and parts of a URL, shared by both widths.
enum { SHU_BAD = 0x80070057u };
u32 WIN(UrlEscapeW, 16) UrlEscapeW(const u16 *url, u16 *out, u32 *size, u32 flags) {
    enum { SPACES_ONLY = 0x04000000, PERCENT = 0x1000, SEGMENT_ONLY = 0x2000, KEEP_QUERY = 0x02000000, UTF8 = 0x40000 };
    static const char digits[] = "0123456789ABCDEF";
    if (!url || !out || !size || !*size) return SHU_BAD;
    u32 n = shu_length(url), used = 0;
    if (n == UINT32_MAX) return SHU_BAD;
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
        unsigned char bytes[4];
        u32 count = 1;
        if (c < 128 || !(flags & UTF8)) bytes[0] = (unsigned char)c;
        else {
            if (c >= 0xd800 && c < 0xdc00 && url[i + 1] >= 0xdc00 && url[i + 1] < 0xe000)
                c = 0x10000 + ((c - 0xd800) << 10) + url[++i] - 0xdc00;
            count = c < 0x800 ? 2 : c < 0x10000 ? 3 : 4;
            for (u32 k = count; k-- > 1; c >>= 6) bytes[k] = 0x80 | (c & 63);
            bytes[0] = (unsigned char)((0xf00 >> count) | c);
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
u32 WIN(UrlGetPartW, 20) UrlGetPartW(const u16 *url, u16 *out, u32 *size, u32 part, u32 flags) {
    UrlParts p;
    if (!url || !out || !size || !*size || !part || part > 6 || (flags & ~1u)) return SHU_BAD;
    if (!split_url(url, &p)) return SHU_BAD;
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
    if (!found) { *out = 0; *size = 0; return 1; }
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
