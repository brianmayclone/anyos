// SPDX-License-Identifier: MIT
// Cookie store of the HTTP objects in http.c, after RFC 6265. Cookies live
// as long as the process. Nothing is written to disk, and there is no list
// of public suffixes: a Domain attribute only needs an inner dot.
DISPATCH_IMPORT void __stdcall GetSystemTimeAsFileTime(int64_t *);
static size_t length(const char *);
static char *duplicate(const char *);
static int same(const char *field, const char *s, size_t n);

typedef struct Cookie {
    struct Cookie *next;
    Handle jar;
    int64_t expires; // FILETIME, 0 for a session cookie
    int secure, hidden, exact;
    char *domain, *path, *name, *value;
} Cookie;
enum { MAX_COOKIES = 3000 };
static Cookie *cookies;
static u32 cookie_count;

static int identical(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}
static void free_cookie(Cookie *c) {
    free(c->domain);
    free(c->path);
    free(c->name);
    free(c->value);
    free(c);
}
// RFC 6265 section 5.1.1. Accepts all three forms of HTTP dates.
static int parse_date(const char *s, u32 n, u16 out[8]) {
    static const char months[] = "janfebmaraprmayjunjulaugsepoctnovdec";
    u32 day = 0, month = 0, year = 0, clock[3] = {0}, seen = 0;
    for (u32 i = 0; i < n;) {
        u32 at = i, v = 0, digits = 0;
        while (i < n && ((s[i] >= '0' && s[i] <= '9') || (s[i] | 32) >= 'a' || s[i] == ':'))
            i++;
        if (i == at) {
            i++;
            continue;
        }
        while (at + digits < i && digits < 5 && s[at + digits] >= '0' && s[at + digits] <= '9')
            v = v * 10 + (u32)(s[at + digits++] - '0');
        if (digits && at + digits < i && s[at + digits] == ':') {
            u32 part = 0;
            clock[0] = clock[1] = clock[2] = 0;
            for (u32 k = at; k < i && part < 3; k++)
                if (s[k] == ':')
                    part++;
                else if (s[k] >= '0' && s[k] <= '9' && clock[part] < 100)
                    clock[part] = clock[part] * 10 + (u32)(s[k] - '0');
            seen |= 1;
        } else if (digits && digits < 3 && !(seen & 2)) {
            day = v;
            seen |= 2;
        } else if (digits && !(seen & 4)) {
            year = v < 70 ? v + 2000 : v < 100 ? v + 1900 : v;
            seen |= 4;
        } else if (!digits && i - at >= 3 && !month) {
            for (u32 k = 0; k < 12; k++)
                if ((s[at] | 32) == months[k * 3] && (s[at + 1] | 32) == months[k * 3 + 1] &&
                    (s[at + 2] | 32) == months[k * 3 + 2])
                    month = k + 1;
        }
    }
    if (seen != 7 || !month || !day || day > 31 || year < 1601 || year > 9999 || clock[0] > 23 ||
        clock[1] > 59 || clock[2] > 60)
        return 0;
    // Sakamoto's method. 0 is Sunday.
    static const unsigned char offset[] = {0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4};
    u32 y = year - (month < 3), week = (y + y / 4 - y / 100 + y / 400 + offset[month - 1] + day) % 7;
    const u16 time[8] = {(u16)year, (u16)month, (u16)week, (u16)day, (u16)clock[0], (u16)clock[1], (u16)clock[2], 0};
    __builtin_memcpy(out, time, sizeof time);
    return 1;
}
static int64_t file_time(const u16 t[8]) {
    u32 y = t[0] - (t[1] < 3), m = (t[1] + 9u) % 12;
    // Days since 1601-01-01 in the proleptic Gregorian calendar.
    u32 days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + t[3] - 1 - 584694;
    return ((int64_t)days * 86400 + t[4] * 3600 + t[5] * 60 + t[6]) * 10000000;
}
static int domain_match(const char *host, const char *domain) {
    size_t a = length(host), b = length(domain);
    if (a < b || !same(domain, host + a - b, b))
        return 0;
    // An address never matches by suffix.
    return a == b || (host[a - b - 1] == '.' && (host[a - 1] < '0' || host[a - 1] > '9'));
}
static int path_match(const char *path, const char *prefix) {
    size_t n = 0;
    while (prefix[n] && path[n] == prefix[n])
        n++;
    return !prefix[n] && (!path[n] || path[n] == '/' || path[n] == '?' || (n && prefix[n - 1] == '/'));
}
static char *part(const char *s, u32 n) {
    while (n && (*s == ' ' || *s == '\t'))
        s++, n--;
    while (n && (s[n - 1] == ' ' || s[n - 1] == '\t'))
        n--;
    char *copy = malloc(n + 1);
    if (copy) {
        if (n)
            __builtin_memcpy(copy, s, n);
        copy[n] = 0;
    }
    return copy;
}
// Store one Set-Cookie value. script is set for callers that may neither
// see nor replace HttpOnly cookies. Returns whether the cookie was accepted.
static int store_cookie(Handle jar, const char *host, const char *path, int secure, int script,
                        const char *text, u32 n) {
    Cookie *c = malloc(sizeof *c);
    int64_t now, age = 0;
    int ok = c != NULL, aged = 0;
    GetSystemTimeAsFileTime(&now);
    if (!c)
        return 0;
    *c = (Cookie){.jar = jar, .exact = 1};
    for (u32 at = 0, field = 0; ok && at <= n; field++) {
        u32 stop = at, equal;
        while (stop < n && text[stop] != ';')
            stop++;
        for (equal = at; equal < stop && text[equal] != '=';)
            equal++;
        char *key = part(text + at, equal - at);
        char *value = equal < stop ? part(text + equal + 1, stop - equal - 1) : part("", 0);
        ok = key && value;
        u32 k = (u32)length(key), v = (u32)length(value);
        if (ok && !field) {
            ok = equal < stop && k;
            c->name = key;
            c->value = value;
            key = value = NULL;
        } else if (ok && k == 7 && same("expires", key, k) && !aged) {
            u16 time[8];
            if (parse_date(value, v, time) && !(c->expires = file_time(time)))
                c->expires = 1;
        } else if (ok && k == 7 && same("max-age", key, k) && v) {
            u32 i = *value == '-';
            for (; i < v && value[i] >= '0' && value[i] <= '9'; i++)
                if (age < 1000000000)
                    age = age * 10 + value[i] - '0';
            if (i == v) {
                aged = 1;
                c->expires = *value == '-' || !age ? 1 : now + age * 10000000;
            }
        } else if (ok && k == 6 && same("domain", key, k) && v) {
            const char *name = value + (*value == '.');
            int inner = 0;
            for (u32 i = 1; *name && name[i]; i++)
                inner |= name[i] == '.';
            ok = *name && domain_match(host, name) && (inner || length(name) == length(host));
            free(c->domain);
            c->domain = duplicate(name);
            c->exact = 0;
        } else if (ok && k == 4 && same("path", key, k)) {
            free(c->path);
            c->path = *value == '/' ? duplicate(value) : NULL;
        } else if (ok && k == 6 && same("secure", key, k)) {
            c->secure = 1;
        } else if (ok && k == 8 && same("httponly", key, k)) {
            c->hidden = 1;
        }
        free(key);
        free(value);
        at = stop + 1;
    }
    if (ok && !c->domain)
        c->domain = duplicate(host);
    if (ok && !c->path) {
        u32 stop = 0;
        for (u32 i = 0; path[i] && path[i] != '?'; i++)
            if (path[i] == '/')
                stop = i;
        c->path = stop ? part(path, stop) : duplicate("/");
    }
    ok = ok && c->domain && c->path && !(c->secure && !secure) && !(c->hidden && script);
    if (!ok) {
        free_cookie(c);
        return 0;
    }
    Cookie *old = NULL;
    size_t depth = length(c->path);
    enter();
    for (Cookie **link = &cookies; *link; link = &(*link)->next) {
        Cookie *o = *link;
        if (o->jar == jar && o->exact == c->exact && length(o->domain) == length(c->domain) &&
            same(o->domain, c->domain, length(c->domain)) && identical(o->path, c->path) &&
            identical(o->name, c->name)) {
            if (o->hidden && script) {
                ok = 0;
                break;
            }
            *link = o->next;
            old = o;
            cookie_count--;
            break;
        }
    }
    if (ok && (!c->expires || c->expires > now) && cookie_count < MAX_COOKIES) {
        // Longer paths come first, then older cookies.
        Cookie **link = &cookies;
        while (*link && length((*link)->path) >= depth)
            link = &(*link)->next;
        c->next = *link;
        *link = c;
        cookie_count++;
        c = NULL;
    }
    leave();
    if (old)
        free_cookie(old);
    if (c)
        free_cookie(c);
    return ok;
}
// The Cookie field for a request, or NULL.
static char *cookies_for(Handle jar, const char *host, const char *path, int secure, int script,
                         const char *name) {
    int64_t now;
    char *out = NULL;
    GetSystemTimeAsFileTime(&now);
    enter();
    for (int pass = 0; pass < 2; pass++) {
        size_t n = 0;
        for (Cookie *c = cookies; c; c = c->next) {
            if (c->jar != jar || (c->secure && !secure) || (c->hidden && script) ||
                (c->expires && c->expires <= now) || !path_match(path, c->path) ||
                !domain_match(host, c->domain) || (c->exact && length(host) != length(c->domain)) ||
                (name && !identical(name, c->name)))
                continue;
            size_t a = length(c->name), b = length(c->value), gap = n ? 2 : 0;
            if (out) {
                __builtin_memcpy(out + n, "; ", gap);
                __builtin_memcpy(out + n + gap, c->name, a);
                out[n + gap + a] = '=';
                __builtin_memcpy(out + n + gap + a + 1, c->value, b);
                out[n + gap + a + 1 + b] = 0;
            }
            n += gap + a + 1 + b;
        }
        if (!n || out || !(out = malloc(n + 1)))
            break;
    }
    leave();
    return out;
}
// Drop the cookies of a jar, or only those without an expiry date.
static void forget_cookies(Handle jar, int all) {
    Cookie *gone = NULL;
    enter();
    for (Cookie **link = &cookies; *link;) {
        Cookie *c = *link;
        if (c->jar == jar && (all || !c->expires)) {
            *link = c->next;
            c->next = gone;
            gone = c;
            cookie_count--;
        } else
            link = &c->next;
    }
    leave();
    while (gone) {
        Cookie *next = gone->next;
        free_cookie(gone);
        gone = next;
    }
}
