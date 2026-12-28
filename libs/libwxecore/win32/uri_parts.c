// SPDX-License-Identifier: MIT
// The parts of an address after RFC 3986, with the habits of Windows: known
// schemes are brought into one form, and paths of files may be written the
// DOS way. All parts lie in one text buffer of the caller.
#include "uri_parts.h"
typedef uint32_t u32;
typedef uint16_t u16;

enum {
    RELATIVE = 1, WILDCARD = 2, IMPLICIT_FILE = 4, NO_FRAGMENT = 8, AS_WRITTEN = 0x10, DOS_PATH = 0x20,
    NO_CRACK = 0x400, NO_PREPARATION = 0x1000, NO_ENCODING = 0x8000
};
enum { UNKNOWN = 0, S_FILE = 9, S_WILDCARD = 23 };
enum { HOST_UNKNOWN, HOST_DNS, HOST_IPV4, HOST_IPV6, HOST_IDN };
// `layered` schemes have a host, the others keep their text as it is.
static const struct { char name[12]; uint8_t number, layered; u16 port; } schemes[] = {
    {"http", 2, 1, 80}, {"https", 11, 1, 443}, {"ftp", 1, 1, 21}, {"file", S_FILE, 1, 0}, {"gopher", 3, 1, 70},
    {"telnet", 7, 1, 23}, {"nntp", 6, 1, 119}, {"wais", 8, 1, 210}, {"mailto", 4, 0, 0}, {"news", 5, 0, 0},
    {"snews", 13, 0, 0}, {"javascript", 15, 0, 0}, {"vbscript", 16, 0, 0}, {"about", 17, 0, 0}, {"res", 18, 0, 0},
    {"mk", 10, 0, 0}, {"shell", 12, 0, 0}, {"local", 14, 0, 0}};

typedef struct { u16 *out; u32 n, room; int full; } Writer;
static void put(Writer *w, u32 c) {
    if (w->n < w->room) w->out[w->n++] = (u16)c;
    else w->full = 1;
}
static void put_hex(Writer *w, u32 c) {
    put(w, '%');
    put(w, "0123456789ABCDEF"[c >> 4 & 15]);
    put(w, "0123456789ABCDEF"[c & 15]);
}
static u32 lower(u32 c) { return c - 'A' < 26 ? c + 32 : c; }
static int letter(u32 c) { return lower(c) - 'a' < 26; }
static int digit(u32 c) { return c - '0' < 10; }
static int hex(u32 c) { return digit(c) ? (int)(c - '0') : lower(c) - 'a' < 6 ? (int)(lower(c) - 'a' + 10) : -1; }
static int among(u32 c, const char *list) {
    for (; *list; ++list) if (c == (uint8_t)*list) return 1;
    return 0;
}
static int unreserved(u32 c) { return letter(c) || digit(c) || among(c, "-._~"); }
static int allowed(u32 c) { return unreserved(c) || among(c, ":/?#[]@!$&'()*+,;="); }
static UriPart part(u32 at, u32 end) { return (UriPart){at, end - at, 1}; }

int wxe_uri_conflict(u32 flags) {
    static const u32 pairs[] = {0x110, 0xc0, 0x600, 0x1800, 0x6000, 0x3, 0x5};
    if (flags >> 18) return 1;
    for (int i = 0; i < 5; ++i) if ((flags & pairs[i]) == pairs[i]) return 1;
    return (flags & (RELATIVE | WILDCARD)) == (RELATIVE | WILDCARD);
}
// The text as given, the address with every character encoded and once more
// for showing it.
size_t wxe_uri_room(size_t n) { return n * 7 + 64; }

// Text up to `end`; `plain` leaves it untouched.
static void copy(Writer *w, const u16 *s, u32 at, u32 end, int plain, int encode, int slash) {
    for (; at < end; ++at) {
        u32 c = s[at];
        if (plain || c > 0x7e) {
            put(w, c);
        } else if (c == '%' && at + 2 < end && hex(s[at + 1]) >= 0 && hex(s[at + 2]) >= 0) {
            u32 value = (u32)(hex(s[at + 1]) << 4 | hex(s[at + 2]));
            if (unreserved(value)) put(w, value);
            else put(w, '%'), put(w, s[at + 1]), put(w, s[at + 2]);
            at += 2;
        } else if (slash && (c == '\\' || c == '/')) {
            put(w, slash);
        } else if (encode && !allowed(c)) {
            put_hex(w, c);
        } else {
            put(w, c);
        }
    }
}
// Takes "." and ".." out of the path that starts at `from`.
static void remove_dots(Writer *w, u32 from, u32 slash) {
    u32 at = from, kept = from, end = w->n;
    while (at < end) {
        u32 next = at + 1; // at a slash, or at the first character
        while (next < end && w->out[next] != slash) ++next;
        u32 name = at + (w->out[at] == slash), n = next - name;
        int one = n == 1 && w->out[name] == '.', two = n == 2 && w->out[name] == '.' && w->out[name + 1] == '.';
        if (one || two) {
            if (two) while (kept > from && w->out[--kept] != slash) {}
            if (next == end) w->out[kept++] = (u16)slash;
        } else {
            while (at < next) w->out[kept++] = w->out[at++];
        }
        at = next;
    }
    w->n = kept;
}
static int is_ipv4(const u16 *s, u32 n) {
    u32 groups = 0, i = 0;
    while (i < n) {
        u32 value = 0, start = i;
        while (i < n && digit(s[i]) && i - start < 3) value = value * 10 + s[i++] - '0';
        if (i == start || value > 255 || ++groups > 4 || (i < n && s[i++] != '.') || (i == n && s[n - 1] == '.')) return 0;
    }
    return groups == 4;
}
// The part of a name that somebody registered: two labels, or three below a
// country that sorts names into short groups, such as co.uk.
static int is_group(const u16 *s, u32 n) {
    static const char names[][4] = {"com", "co", "org", "net", "gov", "edu", "ac", "ne", "or", "go", "mil"};
    for (u32 k = 0; k < sizeof names / sizeof *names; ++k) {
        u32 i = 0;
        while (i < n && i < 3 && names[k][i] && lower(s[i]) == (uint8_t)names[k][i]) ++i;
        if (i == n && !names[k][i]) return 1;
    }
    return 0;
}
static UriPart domain_of(const u16 *s, UriPart host) {
    u32 dots[3], found = 0, end = host.at + host.n;
    for (u32 i = end; i-- > host.at && found < 3;) if (s[i] == '.') dots[found++] = i;
    if (!found) return (UriPart){0};
    int grouped = found > 1 && end - dots[0] == 3 && is_group(s + dots[1] + 1, dots[0] - dots[1] - 1);
    u32 cut = grouped ? 2 : 1;
    return found > cut ? part(dots[cut] + 1, end) : host;
}

typedef struct { const u16 *s; u32 n, at; int plain, encode, layered; u32 number, standard; } Reader;
static u32 stop_at(const Reader *r, u32 from, const char *marks) {
    while (from < r->n && !among(r->s[from], marks)) ++from;
    return from;
}
// [user[:password]@]host[:port]
static int authority(Reader *r, Writer *w, UriParts *p) {
    u32 end = stop_at(r, r->at, r->number ? "/\\?#" : "/?#"), host = r->at, start = w->n;
    for (u32 i = r->at; i < end; ++i) if (r->s[i] == '@') host = i + 1;
    if (host > r->at) {
        u32 info = w->n, colon = r->at;
        while (colon < host - 1 && r->s[colon] != ':') ++colon;
        copy(w, r->s, r->at, colon, r->plain, r->encode, 0);
        p->text[URI_USER_NAME] = part(info, w->n);
        if (colon < host - 1) {
            put(w, ':');
            u32 secret = w->n;
            copy(w, r->s, colon + 1, host - 1, r->plain, r->encode, 0);
            p->text[URI_PASSWORD] = part(secret, w->n);
        }
        p->text[URI_USER_INFO] = part(info, w->n);
        put(w, '@');
    }
    u32 stop = host, first = w->n;
    if (host < end && r->s[host] == '[') {
        while (stop < end && r->s[stop] != ']') ++stop;
        if (stop == end) return 0;
        for (u32 i = host + 1; i < stop; ++i) if (hex(r->s[i]) < 0 && !among(r->s[i], ":.%")) return 0;
        ++stop;
        p->host_type = HOST_IPV6;
    } else {
        while (stop < end && r->s[stop] != ':') ++stop;
        p->host_type = stop > host ? HOST_DNS : HOST_UNKNOWN;
        for (u32 i = host; i < stop; ++i) {
            if (r->s[i] > 0x7e) p->host_type = HOST_IDN;
            else if (r->number && !allowed(r->s[i]) && r->s[i] != '%') return 0;
        }
    }
    if (stop == host && r->number && r->number != S_FILE) return 0;
    for (u32 i = host; i < stop; ++i) put(w, r->plain ? r->s[i] : lower(r->s[i]));
    if (stop > host) {
        UriPart whole = part(first, w->n);
        if (p->host_type == HOST_DNS && !w->full && is_ipv4(w->out + first, whole.n)) p->host_type = HOST_IPV4;
        if (p->host_type == HOST_DNS || p->host_type == HOST_IDN) p->text[URI_DOMAIN] = domain_of(w->out, whole);
        if (p->host_type == HOST_IPV6) ++whole.at, whole.n -= 2; // without the brackets
        p->text[URI_HOST] = whole;
    }
    p->port = r->standard, p->has_port = r->standard != 0;
    if (stop < end) {
        if (r->s[stop] != ':') return 0;
        u32 value = 0, digits = stop + 1;
        for (u32 i = digits; i < end; ++i) {
            if (!digit(r->s[i]) || (value = value * 10 + r->s[i] - '0') > 65535) return 0;
        }
        if (digits < end) {
            p->port = value, p->has_port = 1;
            if (r->plain || value != r->standard) copy(w, r->s, stop, end, 1, 0, 0);
        }
    }
    if (w->n > start) p->text[URI_AUTHORITY] = part(start, w->n);
    r->at = end;
    return 1;
}
static void path(Reader *r, Writer *w, UriParts *p, u32 end, int slash) {
    u32 start = w->n;
    copy(w, r->s, r->at, end, r->plain, r->encode, slash);
    if (slash && !r->plain && !w->full) remove_dots(w, start, (u32)slash);
    if (r->layered && !r->plain && w->n == start && r->number != S_FILE) put(w, '/');
    if (w->n > start) p->text[URI_PATH] = part(start, w->n);
    r->at = end;
}
// A name of a file as DOS writes it. '%' and '#' have no meaning in it.
static void dos_file(Reader *r, Writer *w, UriParts *p, u32 flags) {
    int dos = (flags & DOS_PATH) != 0, share = among(r->s[r->at], "\\/");
    u32 slash = dos ? '\\' : '/';
    put(w, '/'), put(w, '/');
    if (share) {
        r->at += 2;
        u32 end = stop_at(r, r->at, "/\\"), start = w->n;
        for (; r->at < end; ++r->at) put(w, lower(r->s[r->at]));
        p->text[URI_HOST] = p->text[URI_AUTHORITY] = part(start, w->n);
        p->host_type = HOST_DNS;
    } else if (!dos) {
        put(w, '/');
    }
    u32 start = w->n - (!share && !dos);
    for (; r->at < r->n; ++r->at) {
        u32 c = r->s[r->at];
        if (c == '\\' || c == '/') put(w, slash);
        else if (!dos && c <= 0x7e && (!allowed(c) || c == '#' || c == '?')) put_hex(w, c);
        else put(w, c);
    }
    if (!w->full) remove_dots(w, start + (share ? 0 : dos ? 2 : 3), slash);
    p->text[URI_PATH] = part(start, w->n);
}
static void extension(const u16 *s, UriParts *p) {
    const UriPart *whole = p->text + URI_PATH;
    for (u32 end = whole->at + whole->n, i = end; whole->there && i-- > whole->at && !among(s[i], "/\\");) {
        if (s[i] != '.') continue;
        p->text[URI_EXTENSION] = part(i, end);
        return;
    }
}

int wxe_uri_split(const u16 *text, u32 n, u32 flags, UriParts *p, u16 *store, u32 room) {
    Writer w = {store, 0, room, 0};
    if (!(flags & NO_PREPARATION)) {
        while (n && *text <= ' ') ++text, --n;
        while (n && text[n - 1] <= ' ') --n;
    }
    for (u32 i = 0; i < n; ++i) if (flags & NO_PREPARATION || !among(text[i], "\t\r\n")) put(&w, text[i]);
    u32 raw = w.n;
    if (!raw || w.full) return 0;
    p->text[URI_RAW] = part(0, raw);
    Reader r = {.s = store, .n = raw, .plain = (flags & AS_WRITTEN) != 0};
    int drive = raw > 1 && letter(store[0]) && store[1] == ':' && (raw == 2 || among(store[2], "\\/"));
    int share = raw > 2 && store[0] == '\\' && store[1] == '\\';
    u32 colon = 0;
    while (colon < raw && (letter(store[colon]) || (colon && (digit(store[colon]) || among(store[colon], "+-."))))) ++colon;
    int named = colon && colon < raw && store[colon] == ':' && !drive;
    u32 start = w.n, scheme = S_WILDCARD;
    if ((drive || share) && flags & IMPLICIT_FILE) {
        for (const char *c = "file"; *c; ++c) put(&w, (uint8_t)*c);
        p->scheme = S_FILE;
        p->text[URI_SCHEME_NAME] = part(start, w.n);
        put(&w, ':');
        dos_file(&r, &w, p, flags);
    } else if (named || (flags & WILDCARD && !drive && !share)) {
        if (named) {
            scheme = UNKNOWN;
            for (u32 k = 0; k < sizeof schemes / sizeof *schemes; ++k) {
                u32 i = 0;
                while (i < colon && lower(store[i]) == (uint8_t)schemes[k].name[i]) ++i;
                if (i != colon || schemes[k].name[i]) continue;
                scheme = schemes[k].number, r.layered = schemes[k].layered, r.standard = schemes[k].port;
            }
            for (u32 i = 0; i < colon; ++i) put(&w, r.plain ? store[i] : lower(store[i]));
            r.at = colon + 1;
        } else {
            put(&w, '*');
        }
        p->scheme = r.number = scheme;
        p->text[URI_SCHEME_NAME] = part(start, w.n);
        put(&w, ':');
        r.encode = r.layered && !(flags & NO_ENCODING);
        int slashes = r.at + 1 < raw && among(store[r.at], "/\\") && among(store[r.at + 1], "/\\");
        if (scheme == UNKNOWN) slashes = slashes && store[r.at] == '/' && store[r.at + 1] == '/' && !(flags & NO_CRACK);
        if (r.layered && !slashes) return 0;
        u32 after = r.at + 2;
        if (scheme == S_FILE && slashes) {
            // file:///C:/x, file://C:\x and file:C:\x name the same file.
            u32 at = after + (after < raw && among(store[after], "/\\"));
            if (at + 1 < raw && letter(store[at]) && store[at + 1] == ':') {
                int dos = (flags & DOS_PATH) != 0;
                put(&w, '/'), put(&w, '/');
                u32 begin = w.n;
                if (!dos) put(&w, '/');
                r.at = at;
                u32 end = stop_at(&r, at, "?#");
                copy(&w, store, at, end, r.plain, r.encode && !dos, r.plain ? 0 : dos ? '\\' : '/');
                if (!r.plain && !w.full) remove_dots(&w, begin + (dos ? 2 : 3), dos ? '\\' : '/');
                p->text[URI_PATH] = part(begin, w.n);
                r.at = end, slashes = 0;
            }
        }
        if (slashes) {
            put(&w, '/'), put(&w, '/');
            r.at = after;
            if (!authority(&r, &w, p)) return 0;
        }
        if (scheme == S_WILDCARD && !authority(&r, &w, p)) return 0;
        int all = scheme == 15 || scheme == 16; // a script is one piece of text
        if (!p->text[URI_PATH].there || scheme != S_FILE)
            path(&r, &w, p, all ? raw : stop_at(&r, r.at, "?#"), r.layered && !r.plain ? '/' : 0);
    } else {
        if (!(flags & RELATIVE)) return 0;
        r.plain = 1;
        path(&r, &w, p, stop_at(&r, 0, flags & NO_FRAGMENT ? "?" : "?#"), 0);
    }
    u32 first = p->text[URI_PATH].there ? p->text[URI_PATH].at : w.n;
    if (r.at < raw && store[r.at] == '?') {
        u32 end = stop_at(&r, r.at, "#"), at = w.n;
        copy(&w, store, r.at, end, r.plain, r.encode, 0);
        p->text[URI_QUERY] = part(at, w.n);
        r.at = end;
    }
    if (w.n > first) p->text[URI_PATH_AND_QUERY] = part(first, w.n);
    if (r.at < raw) {
        u32 at = w.n;
        copy(&w, store, r.at, raw, r.plain, r.encode, 0);
        p->text[URI_FRAGMENT] = part(at, w.n);
    }
    u32 end = w.n;
    if (p->text[URI_SCHEME_NAME].there) p->text[URI_ABSOLUTE] = part(start, end);
    p->text[URI_DISPLAY] = part(start, end);
    if (p->text[URI_USER_INFO].there) { // is not shown
        u32 at = w.n, info = p->text[URI_USER_INFO].at;
        copy(&w, store, start, info, 1, 0, 0);
        copy(&w, store, info + p->text[URI_USER_INFO].n + 1, end, 1, 0, 0);
        p->text[URI_DISPLAY] = part(at, w.n);
    }
    if (!w.full && (!named || r.layered || p->text[URI_HOST].there)) extension(store, p);
    return !w.full;
}
