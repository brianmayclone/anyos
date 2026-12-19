// SPDX-License-Identifier: MIT
// Internet settings are local to the current WXE user. A query never
// evaluates an auto-config script or connects to a proxy.
#include "dispatcher.h"
typedef uintptr_t Handle;
#ifdef _M_IX86
#define WxeHttpStart(in, out) wxe_call(0x2ad, in, out, 0, 0)
void *malloc(size_t);
void free(void *);
#else
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
DISPATCH_IMPORT u32 WxeHttpStart(u32, u32);
static void *malloc(size_t n) { return HeapAlloc(GetProcessHeap(), 8, n); }
static void free(void *p) {
    if (p)
        HeapFree(GetProcessHeap(), 0, p);
}
#endif
long __stdcall RegGetValueW(Handle, const u16 *, const u16 *, u32, u32 *, void *, u32 *);

static const u16 settings[] = L"Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings";
static int fail(u32 code) {
    SetLastError(code);
    return 0;
}
static int read_value(const u16 *name, u32 type, void *out, u32 *size) {
    return RegGetValueW(0x80000001u, settings, name, type, NULL, out, size);
}
void *__stdcall GlobalAlloc(u32, size_t);
void *__stdcall GlobalFree(void *);
static int read_string(const u16 *name, u16 **out, int *present) {
    u32 n = 0;
    int err = read_value(name, 2, NULL, &n);
    if (err == 2 || err == 3)
        return 0;
    if (err)
        return err;
    if (n > 65536 || (n & 1))
        return 13;
    *present = 1;
    if (!n)
        return 0;
    u16 *p = GlobalAlloc(0, n + 2);
    if (!p)
        return 8;
    err = read_value(name, 2, p, &n);
    if (err || (n & 1) || !*p) {
        GlobalFree(p);
        return err ? err : ((n & 1) ? 13 : 0);
    }
    p[n / 2] = 0;
    *out = p;
    return 0;
}
typedef struct {
    int detect;
    u16 *url, *proxy, *bypass;
} Config;
int WIN(WinHttpGetIEProxyConfigForCurrentUser, 4) WinHttpGetIEProxyConfigForCurrentUser(Config *out) {
    if (!out)
        return fail(87);
    *out = (Config){0};
    Config config = {0};
    int present = 0;
    u32 enabled = 0, detect = 0, n = 4;
    int err = read_value(L"ProxyEnable", 16, &enabled, &n);
    if (!err)
        present = 1;
    else if (err != 2 && err != 3)
        return fail(err);
    n = 4;
    err = read_value(L"AutoDetect", 16, &detect, &n);
    if (!err)
        present = 1;
    else if (err != 2 && err != 3)
        return fail(err);
    config.detect = detect != 0;
    err = read_string(L"AutoConfigURL", &config.url, &present);
    if (!err && enabled)
        err = read_string(L"ProxyServer", &config.proxy, &present);
    if (!err && enabled)
        err = read_string(L"ProxyOverride", &config.bypass, &present);
    if (err || !present) {
        GlobalFree(config.url);
        GlobalFree(config.proxy);
        GlobalFree(config.bypass);
        return fail(err ? err : 2);
    }
    *out = config;
    return 1;
}
// A handle identifies an object and its generation. Only one operation
// may mutate an object at a time. Never hold the slot lock across I/O.
int __stdcall CreatePipe(Handle *, Handle *, const void *, u32);
#ifdef _M_IX86
int __stdcall ReadFile(Handle, void *, u32, u32 *, void *);
#else
int WxeDispatchRead(Handle, void *, u32, u32 *, void *);
#define ReadFile WxeDispatchRead
#endif
DISPATCH_IMPORT int __stdcall WriteFile(Handle, const void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall CloseHandle(Handle);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);

typedef void(__stdcall *Notify)(Handle, uintptr_t, u32, void *, u32);
enum { SESSION = 1, CONNECTION, REQUEST, SLOTS = 128, MAX_HEADERS = 65536 };
typedef struct {
    Handle id, parent, rx;
    u32 kind, flags, access, timeouts[4], mask, disabled, secure_protocols;
    Notify notify, internet_notify;
    uintptr_t context;
    unsigned short port;
    int busy, closed, sent, received, eof;
    char *agent, *host, *method, *path, *headers, *response;
    u32 status, remaining;
} Http;
static Http *table[SLOTS];
static u32 generation, lock;
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }
// WinINet statuses are numbers, independent of the WinHTTP callback mask.
// The request stays busy while calling out, so a close defers destruction
// until finish(). Do not hold the table lock across application code.
enum { INET_SENDING = 30, INET_RECEIVING = 40, INET_RECEIVED = 41,
       INET_CREATED = 60, INET_CLOSING = 70 };
static int progress(Http *p, u32 status, void *data, u32 bytes) {
    if (!p->internet_notify || !p->context)
        return 1;
    u32 saved = GetLastError();
    p->internet_notify(status == INET_CREATED ? p->parent : p->id, p->context, status, data, bytes);
    SetLastError(saved);
    enter();
    int alive = !p->closed;
    leave();
    return alive;
}
static void dispose(Http *p) {
    if (p->rx)
        CloseHandle(p->rx);
    if (p->notify && (p->mask & 0x800))
        p->notify(p->id, p->context, 0x800, NULL, 0);
    if (p->id && p->internet_notify && p->context) {
        Handle id = p->id;
        progress(p, INET_CLOSING, &id, sizeof id);
    }
    free(p->agent);
    free(p->host);
    free(p->method);
    free(p->path);
    free(p->headers);
    free(p->response);
    free(p);
}
static Http *get(Handle h, u32 kind) {
    enter();
    Http *p = table[h % SLOTS];
    u32 e = (!p || p->id != h) ? 6 : (kind && kind != p->kind) ? 12018 : p->busy ? 12019 : 0;
    if (!e)
        p->busy = 1;
    leave();
    if (e) {
        fail(e);
        return NULL;
    }
    return p;
}
static int finish(Http *p, u32 error) {
    enter();
    p->busy = 0;
    int closed = p->closed;
    leave();
    if (closed)
        dispose(p);
    return error ? fail(error) : 1;
}
static Handle publish(Http *p) {
    enter();
    for (unsigned i = 0; i < SLOTS; i++)
        if (!table[i]) {
            Handle h = 0x5b000000 | ((++generation & 0x1ffff) << 7) | i;
            p->id = h;
            table[i] = p;
            leave();
            return h;
        }
    leave();
    p->notify = NULL;
    dispose(p);
    return fail(8);
}
int WIN(WinHttpCloseHandle, 4) WinHttpCloseHandle(Handle h) {
    enter();
    Http *p = table[h % SLOTS];
    if (!p || p->id != h) {
        leave();
        return fail(6);
    }
    table[h % SLOTS] = NULL;
    p->closed = 1;
    int busy = p->busy;
    leave();
    if (!busy)
        dispose(p);
    return 1;
}
static size_t length(const char *s) {
    size_t n = 0;
    if (s)
        while (s[n])
            n++;
    return n;
}
static char *duplicate(const char *s) {
    size_t n = length(s) + 1;
    char *d = malloc(n);
    if (d)
        __builtin_memcpy(d, s, n);
    return d;
}
static char *ascii(const u16 *s, u32 n, u32 limit, int lines) {
    if (!s)
        return NULL;
    u32 i = 0;
    while (i < n && i < limit && s[i]) {
        if (s[i] > 126 || (s[i] < 32 && !(lines && (s[i] == '\n' || s[i] == '\r' || s[i] == '\t'))))
            return NULL;
        i++;
    }
    if (i < n && s[i])
        return NULL;
    char *copy = malloc(i + 1);
    if (!copy)
        return NULL;
    for (u32 j = 0; j < i; j++)
        copy[j] = (char)s[j];
    copy[i] = 0;
    return copy;
}
static Http *create(u32 kind, Http *parent) {
    Http *p = malloc(sizeof *p);
    if (!p)
        return NULL;
    *p = (Http){.kind = kind, .timeouts = {UINT32_MAX, 60000, 30000, 30000}, .secure_protocols = 0x800};
    if (parent) {
        p->parent = parent->id;
        p->port = parent->port;
        p->access = parent->access;
        p->flags = parent->flags;
        p->notify = parent->notify;
        p->internet_notify = parent->internet_notify;
        p->mask = parent->mask;
        p->context = parent->context;
        p->disabled = parent->disabled;
        p->secure_protocols = parent->secure_protocols;
        __builtin_memcpy(p->timeouts, parent->timeouts, sizeof p->timeouts);
        if (parent->agent)
            p->agent = duplicate(parent->agent);
        if (parent->host)
            p->host = duplicate(parent->host);
        if ((parent->agent && !p->agent) || (parent->host && !p->host)) {
            p->notify = NULL;
            dispose(p);
            return NULL;
        }
    }
    return p;
}
Handle WIN(WinHttpOpen, 20)
    WinHttpOpen(const u16 *agent, u32 access, const u16 *proxy, const u16 *bypass, u32 flags) {
    if ((access != 0 && access != 1 && access != 4) || proxy || bypass ||
        (flags && flags != 0x10000000 && flags != 0x30000000))
        return fail(50);
    Http *p = create(SESSION, NULL);
    if (!p)
        return fail(8);
    if (agent && !(p->agent = ascii(agent, UINT32_MAX, 4096, 0))) {
        dispose(p);
        return fail(87);
    }
    p->access = access;
    p->flags = flags;
    return publish(p);
}
Handle WIN(WinHttpConnect, 16) WinHttpConnect(Handle h, const u16 *host, u16 port, u32 reserved) {
    if (reserved || !host || !*host)
        return fail(87);
    Http *parent = get(h, SESSION);
    if (!parent)
        return 0;
    Http *p = create(CONNECTION, parent);
    finish(parent, 0);
    if (!p)
        return fail(8);
    p->port = port;
    if (!(p->host = ascii(host, UINT32_MAX, 253, 0))) {
        p->notify = NULL;
        dispose(p);
        return fail(12005);
    }
    return publish(p);
}
static int append(Http *p, const char *prefix, const char *value) {
    size_t a = length(p->headers), b = length(prefix), c = length(value);
    if (!c || a + b + c + 2 > MAX_HEADERS)
        return 87;
    char *s = malloc(a + b + c + 3);
    if (!s)
        return 8;
    if (a)
        __builtin_memcpy(s, p->headers, a);
    if (b)
        __builtin_memcpy(s + a, prefix, b);
    __builtin_memcpy(s + a + b, value, c);
    size_t n = a + b + c;
    if (c < 2 || value[c - 2] != '\r' || value[c - 1] != '\n') {
        s[n++] = '\r';
        s[n++] = '\n';
    }
    s[n] = 0;
    free(p->headers);
    p->headers = s;
    return 0;
}
static int add(Http *p, const u16 *s, u32 n) {
    char *line = ascii(s, n, MAX_HEADERS, 1);
    if (!line)
        return 87;
    int e = append(p, NULL, line);
    free(line);
    return e;
}
Handle WIN(WinHttpOpenRequest, 28)
    WinHttpOpenRequest(Handle h, const u16 *verb, const u16 *path, const u16 *version, const u16 *referer,
                       const u16 *const *accept, u32 flags) {
    if (flags & ~0x8001c0u)
        return fail(50);
    Http *parent = get(h, CONNECTION);
    if (!parent)
        return 0;
    Http *p = create(REQUEST, parent);
    finish(parent, 0);
    if (!p)
        return fail(8);
    p->flags |= flags;
    p->method = ascii(verb ? verb : L"GET", UINT32_MAX, 32, 0);
    p->path = ascii(path && *path ? path : L"/", UINT32_MAX, 16384, 0);
    int e = (!p->method || !p->path || p->path[0] != '/') ? 87 : 0;
    if (version) {
        const u16 *v = L"HTTP/1.1";
        while (*v && *version == *v) {
            v++;
            version++;
        }
        if (*v || *version)
            e = 50;
    }
    if (!e && p->agent && *p->agent)
        e = append(p, "User-Agent: ", p->agent);
    if (!e && referer) {
        char *s = ascii(referer, UINT32_MAX, 16384, 0);
        e = append(p, "Referer: ", s);
        free(s);
    }
    for (unsigned i = 0; !e && accept && accept[i]; i++) {
        if (i == 32) {
            e = 87;
            break;
        }
        char *s = ascii(accept[i], UINT32_MAX, 4096, 0);
        e = append(p, "Accept: ", s);
        free(s);
    }
    if (!e && (flags & 0x100))
        e = append(p, "Cache-Control: ", "no-cache");
    if (e) {
        p->notify = NULL;
        dispose(p);
        return fail(e);
    }
    return publish(p);
}
int WIN(WinHttpSetTimeouts, 20)
    WinHttpSetTimeouts(Handle h, int resolve, int connect, int send_ms, int recv) {
    int t[] = {resolve, connect, send_ms, recv};
    for (int i = 0; i < 4; i++)
        if (t[i] < -1)
            return fail(87);
    Http *p = get(h, 0);
    if (!p)
        return 0;
    for (int i = 0; i < 4; i++)
        p->timeouts[i] = t[i] <= 0 ? UINT32_MAX : (u32)t[i];
    return finish(p, 0);
}
int WIN(WinHttpAddRequestHeaders, 16) WinHttpAddRequestHeaders(Handle h, const u16 *s, u32 n, u32 flags) {
    if (flags & ~0x20000000u)
        return fail(50);
    Http *p = get(h, REQUEST);
    if (!p)
        return 0;
    return finish(p, p->sent ? 12019 : add(p, s, n));
}
WIN(WinHttpSetStatusCallback, 16)
Notify WinHttpSetStatusCallback(Handle h, Notify proc, u32 mask, uintptr_t reserved) {
    if (reserved) {
        fail(87);
        return (Notify)UINTPTR_MAX;
    }
    Http *p = get(h, 0);
    if (!p)
        return (Notify)UINTPTR_MAX;
    Notify old = p->notify;
    p->notify = proc;
    p->mask = mask;
    finish(p, 0);
    return old;
}

static u32 *timeout(Http *p, u32 opt) {
    switch (opt) {
    case 2:
        return &p->timeouts[0];
    case 3:
        return &p->timeouts[1];
    case 5:
        return &p->timeouts[2];
    case 6:
        return &p->timeouts[3];
    default:
        return NULL;
    }
}
int WIN(WinHttpSetOption, 16) WinHttpSetOption(Handle h, u32 opt, const void *data, u32 n) {
    if (!data)
        return fail(87);
    Http *p = get(h, 0);
    if (!p)
        return 0;
    if (opt == 45 && n == sizeof(uintptr_t)) {
        __builtin_memcpy(&p->context, data, n);
        return finish(p, 0);
    }
    if (opt == 38 && n == sizeof(Handle) * 3) {
        if (*(const u32 *)data != 1)
            return finish(p, 50);
        p->access = 1;
        return finish(p, 0);
    }
    if (n != 4)
        return finish(p, 87);
    u32 value;
    __builtin_memcpy(&value, data, 4);
    u32 *t = timeout(p, opt);
    if (t)
        *t = value ? value : UINT32_MAX;
    else if (opt == 63 && !(value & ~15u))
        p->disabled |= value;
    else if (opt == 84 && (value & 0x800))
        p->secure_protocols = 0x800;
    else if (opt != 88 || value != 0)
        return finish(p, 12009);
    return finish(p, 0);
}
static u32 copy_out(const void *src, u32 needed, void *out, u32 *size) {
    if (!out || *size < needed) {
        *size = needed;
        return 122;
    }
    __builtin_memcpy(out, src, needed);
    *size = needed;
    return 0;
}
static u32 wide_out(const char *text, u32 count, void *out, u32 *size) {
    if (!out || *size < (count + 1) * 2) {
        *size = (count + 1) * 2;
        return 122;
    }
    u16 *w = out;
    for (u32 i = 0; i < count; i++)
        w[i] = (unsigned char)text[i];
    w[count] = 0;
    *size = count * 2;
    return 0;
}
int WIN(WinHttpQueryOption, 16) WinHttpQueryOption(Handle h, u32 opt, void *out, u32 *size) {
    if (!size)
        return fail(87);
    Http *p = get(h, 0);
    if (!p)
        return 0;
    u32 *field = timeout(p, opt);
    if (opt == 9)
        field = &p->kind;
    if (opt == 84)
        field = &p->secure_protocols;
    if (field)
        return finish(p, copy_out(field, 4, out, size));
    if (opt == 41)
        return finish(p, wide_out(p->agent, (u32)length(p->agent), out, size));
    if (opt == 21 || opt == 45)
        return finish(p, copy_out(opt == 21 ? &p->parent : &p->context, sizeof(Handle), out, size));
    return finish(p, 12009);
}
static int write_all(Handle fd, const void *data, u32 bytes) {
    const unsigned char *src = data;
    while (bytes) {
        u32 n = 0;
        if (!WriteFile(fd, src, bytes, &n, NULL) || !n || n > bytes)
            return 0;
        src += n;
        bytes -= n;
    }
    return 1;
}
static int read_all(Handle fd, void *data, u32 bytes) {
    unsigned char *dst = data;
    while (bytes) {
        u32 n = 0;
        if (!ReadFile(fd, dst, bytes, &n, NULL) || !n || n > bytes)
            return 0;
        dst += n;
        bytes -= n;
    }
    return 1;
}
static int start(Http *p, const void *data, u32 count) {
    if (p->access != 1) {
        Config cfg;
        if (WinHttpGetIEProxyConfigForCurrentUser(&cfg)) {
            int need = cfg.detect || cfg.url || cfg.proxy;
            GlobalFree(cfg.url);
            GlobalFree(cfg.proxy);
            GlobalFree(cfg.bypass);
            if (need)
                return 50;
        } else if (GetLastError() != 2)
            return 12078;
    }
    Handle in, tx, rx, out;
    if (!CreatePipe(&in, &tx, NULL, 0))
        return 8;
    if (!CreatePipe(&rx, &out, NULL, 0)) {
        CloseHandle(in);
        CloseHandle(tx);
        return 8;
    }
    u32 tid = WxeHttpStart((u32)in, (u32)out);
    CloseHandle(in);
    CloseHandle(out);
    u32 secure = (p->flags & 0x800000) != 0;
    u32 info[] = {0x31504857,
                  (u32)length(p->host),
                  p->port  ? p->port
                  : secure ? 443u
                           : 80u,
                  secure,
                  (u32)length(p->method),
                  (u32)length(p->path),
                  (u32)length(p->headers),
                  count,
                  p->timeouts[0],
                  p->timeouts[1],
                  p->timeouts[2],
                  p->timeouts[3]};
    int ok = tid && write_all(tx, info, sizeof info) && write_all(tx, p->host, info[1]) &&
             write_all(tx, p->method, info[4]) && write_all(tx, p->path, info[5]) &&
             write_all(tx, p->headers, info[6]) && write_all(tx, data, count);
    CloseHandle(tx);
    if (!ok) {
        CloseHandle(rx);
        return tid ? 12030 : 5;
    }
    p->rx = rx;
    p->sent = 1;
    return 0;
}
static int complete(Http *p, u32 event, void *data, u32 n) {
    Handle h = p->id;
    Notify cb = (p->mask & event) ? p->notify : NULL;
    uintptr_t ctx = p->context;
    finish(p, 0);
    if (cb)
        cb(h, ctx, event, data, n);
    return 1;
}
int WIN(WinHttpSendRequest, 28) WinHttpSendRequest(Handle h, const u16 *headers, u32 n, const void *body,
                                                   u32 size, u32 total, uintptr_t ctx) {
    if ((!body && size) || (!headers && n) || size > total || size > 16777216)
        return fail(87);
    if (size != total)
        return fail(50);
    Http *p = get(h, REQUEST);
    if (!p)
        return 0;
    if (p->sent)
        return finish(p, 12019);
    int e = headers && n ? add(p, headers, n) : 0;
    if (ctx)
        p->context = ctx;
    if (!e && !progress(p, INET_SENDING, NULL, 0))
        e = 12017; // ERROR_INTERNET_OPERATION_CANCELLED
    if (!e)
        e = start(p, body, size);
    if (e)
        return finish(p, e);
    return complete(p, 0x400000, NULL, 0);
}
int WIN(WinHttpReceiveResponse, 8) WinHttpReceiveResponse(Handle h, void *reserved) {
    if (reserved)
        return fail(87);
    Http *p = get(h, REQUEST);
    if (!p)
        return 0;
    if (!p->sent || p->received || !p->rx)
        return finish(p, 12019);
    if (!progress(p, INET_RECEIVING, NULL, 0))
        return finish(p, 12017);
    u32 error = 0, n = 0;
    if (!read_all(p->rx, &error, 4) || error)
        return finish(p, error ? error : 12030);
    if (!read_all(p->rx, &p->status, 4) || !read_all(p->rx, &n, 4) || n > MAX_HEADERS || !n)
        return finish(p, 12152);
    char *raw = malloc(n + 1);
    if (!raw)
        return finish(p, 8);
    if (!read_all(p->rx, raw, n)) {
        free(raw);
        return finish(p, 12030);
    }
    raw[n] = 0;
    p->response = raw;
    p->received = 1;
    if (!progress(p, INET_RECEIVED, &n, sizeof n))
        return finish(p, 12017);
    return complete(p, 0x20000, NULL, 0);
}
static u32 available(Http *p) {
    if (!p->received)
        return 12019;
    if (!p->remaining && !p->eof) {
        u32 count;
        if (!read_all(p->rx, &count, 4) || count > 8192)
            return 12030;
        if (!count) {
            p->eof = 1;
            CloseHandle(p->rx);
            p->rx = 0;
        }
        p->remaining = count;
    }
    return 0;
}
int WIN(WinHttpQueryDataAvailable, 8) WinHttpQueryDataAvailable(Handle h, u32 *out) {
    Http *p = get(h, REQUEST);
    if (!p)
        return 0;
    if (!out && !(p->flags & 0x10000000))
        return finish(p, 87);
    u32 err = available(p);
    if (err)
        return finish(p, err);
    u32 n = p->remaining;
    if (out)
        *out = n;
    return complete(p, 0x40000, &n, 4);
}
int WIN(WinHttpReadData, 16) WinHttpReadData(Handle h, void *data, u32 cap, u32 *done) {
    if (!data && cap)
        return fail(87);
    if (done)
        *done = 0;
    Http *p = get(h, REQUEST);
    if (!p)
        return 0;
    if (!done && !(p->flags & 0x10000000))
        return finish(p, 87);
    u32 err = available(p);
    if (err)
        return finish(p, err);
    u32 n = p->remaining < cap ? p->remaining : cap;
    if (!read_all(p->rx, data, n))
        return finish(p, 12030);
    p->remaining -= n;
    if (done)
        *done = n;
    return complete(p, 0x80000, data, n);
}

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
    while (*s) {
        const char *start = s, *colon = NULL;
        while (*s && *s != '\r') {
            if (*s == ':' && !colon)
                colon = s;
            s++;
        }
        if (colon && same(key, start, (size_t)(colon - start)) && !index--) {
            start = colon + 1;
            while (start < s && (*start == ' ' || *start == '\t'))
                start++;
            while (s > start && (s[-1] == ' ' || s[-1] == '\t'))
                s--;
            *len = (u32)(s - start);
            return start;
        }
        if (!*s)
            break;
        s += 2;
    }
    return NULL;
}
int WIN(WinHttpQueryHeaders, 24)
    WinHttpQueryHeaders(Handle h, u32 code, const u16 *name, void *out, u32 *size, u32 *index) {
    if (!size || (code & ~0x2000ffffu))
        return fail(87);
    Http *p = get(h, REQUEST);
    if (!p)
        return 0;
    if (!p->received)
        return finish(p, 12019);
    u32 item = index ? *index : 0, n = 0;
    const char *key = NULL, *value = NULL;
    char *custom = NULL;
    switch (code & 65535) {
    case 1:
        key = "Content-Type";
        break;
    case 5:
        key = "Content-Length";
        break;
    case 9:
        key = "Date";
        break;
    case 11:
        key = "Last-Modified";
        break;
    case 19:
        if (!item) {
            value = p->response + 9;
            n = 3;
        }
        break;
    case 22:
        if (!item) {
            value = p->response;
            n = (u32)length(value);
        }
        break;
    case 33:
        key = "Location";
        break;
    case 65535:
        custom = ascii(name, UINT32_MAX, 256, 0);
        key = custom;
        break;
    default:
        return finish(p, 50);
    }
    if (key)
        value = header(p->response, key, item, &n);
    free(custom);
    if (!value)
        return finish(p, 12150);
    u32 err;
    if (code & 0x20000000) {
        u32 v = 0;
        if (!n)
            return finish(p, 12152);
        for (u32 i = 0; i < n; i++) {
            u32 digit = (u32)value[i] - '0';
            if (digit > 9 || v > (UINT32_MAX - digit) / 10)
                return finish(p, 12152);
            v = v * 10 + digit;
        }
        err = copy_out(&v, 4, out, size);
    } else
        err = wide_out(value, n, out, size);
    if (!err && index)
        (*index)++;
    return finish(p, err);
}

// Synchronous WinINet uses the existing HTTP objects and native worker. Only
// support direct or current-profile connections. Keep WinINet's option IDs,
// context values, handle types and character counts at the ABI boundary.
typedef struct {
    u32 option;
    union {
        u32 flags;
        u16 *text;
        u32 file_time[2];
    } value;
} ConnectionOption;
typedef struct {
    u32 size;
    const u16 *name;
    u32 count, error;
    ConnectionOption *options;
} ConnectionList;
_Static_assert(sizeof(ConnectionOption) == (sizeof(void *) == 4 ? 12 : 16), "INTERNET_PER_CONN_OPTION");
_Static_assert(sizeof(ConnectionList) == (sizeof(void *) == 4 ? 20 : 32), "INTERNET_PER_CONN_OPTION_LIST");

static int connection_options(ConnectionList *list, u32 *size) {
    if (!list || *size < sizeof *list) {
        *size = sizeof *list;
        return fail(122);
    }
    if (list->size != sizeof *list || !list->count || list->count > 32 || !list->options)
        return fail(87);
    if (list->name)
        return fail(50);
    u32 seen = 0;
    for (u32 i = 0; i < list->count; i++) {
        u32 id = list->options[i].option;
        if (((id < 1 || id > 4) && id != 10) || (seen & (1u << id))) {
            list->error = i;
            return fail(87);
        }
        seen |= 1u << id;
    }
    Config cfg = {0};
    if (!WinHttpGetIEProxyConfigForCurrentUser(&cfg) && GetLastError() != 2)
        return 0;
    u32 flags = (cfg.proxy ? 2 : 0) | (cfg.url ? 4 : 0) | (cfg.detect ? 8 : 0);
    for (u32 i = 0; i < list->count; i++) {
        ConnectionOption *item = list->options + i;
        if (item->option == 1 || item->option == 10) {
            item->value.flags = flags ? flags : 1;
        } else {
            // The caller owns these strings and releases them with GlobalFree.
            u16 **value = item->option == 2 ? &cfg.proxy : item->option == 3 ? &cfg.bypass : &cfg.url;
            item->value.text = *value;
            *value = NULL;
        }
    }
    GlobalFree(cfg.url);
    GlobalFree(cfg.proxy);
    GlobalFree(cfg.bypass);
    *size = sizeof *list;
    return 1;
}

int WIN(InternetQueryOptionW, 16) InternetQueryOptionW(Handle h, u32 id, void *data, u32 *size) {
    if (!size)
        return fail(87);
    if (!h && id == 75)
        return connection_options(data, size);
    if (id == 9) {
        Http *p = get(h, 0);
        if (!p)
            return 0;
        u32 type = p->kind == SESSION ? 1 : p->kind == CONNECTION ? 4 : 13;
        return finish(p, copy_out(&type, 4, data, size));
    }
    if (id == 2 || id == 5 || id == 6 || id == 21 || id == 41 || id == 45)
        return WinHttpQueryOption(h, id == 2 ? 3 : id, data, size);
    return fail(12009);
}
Handle WIN(InternetOpenW, 20)
    InternetOpenW(const u16 *agent, u32 access, const u16 *proxy, const u16 *bypass, u32 flags) {
    if ((access != 0 && access != 1) || flags)
        return fail(50);
    return WinHttpOpen(agent, access, proxy, bypass, 0);
}
int WIN(InternetCloseHandle, 4) InternetCloseHandle(Handle h) { return WinHttpCloseHandle(h); }
WIN(InternetSetStatusCallbackW, 8)
Notify InternetSetStatusCallbackW(Handle h, Notify proc) {
    if (proc == (Notify)UINTPTR_MAX) {
        fail(87);
        return (Notify)UINTPTR_MAX;
    }
    Http *p = get(h, 0);
    if (!p)
        return (Notify)UINTPTR_MAX;
    Notify old = p->internet_notify;
    p->internet_notify = proc;
    finish(p, 0);
    return old;
}
WIN(InternetSetStatusCallbackA, 8)
Notify InternetSetStatusCallbackA(Handle h, Notify proc) {
    // All supported progress notifications carry binary data or no data.
    return InternetSetStatusCallbackW(h, proc);
}
static Handle set_context(Handle h, uintptr_t context) {
    Http *p = get(h, 0);
    if (!p)
        return 0;
    p->context = context;
    Handle id = h;
    int alive = progress(p, INET_CREATED, &id, sizeof id);
    return finish(p, alive ? 0 : 12017) ? h : 0;
}
// The shared worker accepts ASCII wire values, including IDNA A-labels.
static u16 *widen_ascii(const char *data, u32 *n, u32 limit) {
    if (!data)
        return NULL;
    if (*n == UINT32_MAX) {
        *n = 0;
        while (*n < limit && data[*n])
            (*n)++;
    }
    if (*n >= limit)
        return NULL;
    u16 *s = malloc((1 + *n) * 2);
    if (!s)
        return NULL;
    for (u32 i = 0; i < *n; i++) {
        if (!data[i] || (unsigned char)data[i] > 127) {
            free(s);
            return NULL;
        }
        s[i] = (unsigned char)data[i];
    }
    s[*n] = 0;
    return s;
}
Handle WIN(InternetConnectA, 32)
    InternetConnectA(Handle h, const char *host, u16 port, const char *user, const char *password,
                     u32 service, u32 flags, uintptr_t context) {
    if (user || password || service != 3 || flags)
        return fail(50);
    u32 n = UINT32_MAX;
    u16 *w = widen_ascii(host, &n, 254);
    if (!w)
        return fail(87);
    Handle connection = WinHttpConnect(h, w, port, 0);
    u32 err = GetLastError();
    free(w);
    return connection ? set_context(connection, context) : fail(err);
}
Handle WIN(HttpOpenRequestA, 32)
    HttpOpenRequestA(Handle h, const char *verb, const char *path, const char *version, const char *referer,
                     const char *const *accept, u32 flags, uintptr_t context) {
    // No implicit cookies, automatic authentication, UI, redirects or cache.
    // In particular, never accept flags that disable certificate checks.
    if (flags &
        ~(0x80000000u | 0x04000000u | 0x00800000u | 0x00200000u | 0x80000u | 0x40000u | 0x200u | 0x100u))
        return fail(50);
    const char *input[4] = {verb, path, version, referer};
    u16 *s[37];
    u32 err = 0, count = 0;
    for (u32 i = 0; i < 36; i++) {
        const char *v = i < 4 ? input[i] : accept ? accept[i - 4] : NULL;
        if (!v && i >= 4)
            break;
        u32 n = UINT32_MAX;
        s[i] = NULL;
        if (v && !(s[i] = widen_ascii(v, &n, i < 4 ? 16385 : 4097))) {
            err = 87;
            break;
        }
        count++;
        if (i == 35 && accept[32])
            err = 87;
    }
    s[count] = NULL;
    Handle r = 0;
    if (!err) {
        r = WinHttpOpenRequest(h, s[0], s[1], s[2], s[3], (const u16 *const *)(s + 4), flags & 0x800100);
        if (!r)
            err = GetLastError();
    }
    for (u32 i = 0; i < count; i++)
        if (s[i])
            free(s[i]);
    return r ? set_context(r, context) : fail(err);
}
int WIN(HttpAddRequestHeadersA, 16) HttpAddRequestHeadersA(Handle h, const char *headers, u32 n, u32 flags) {
    u16 *text = widen_ascii(headers, &n, MAX_HEADERS + 1);
    if (!text)
        return fail(87);
    int ok = WinHttpAddRequestHeaders(h, text, n, flags);
    u32 err = GetLastError();
    free(text);
    return ok ? 1 : fail(err);
}
int WIN(HttpSendRequestW, 20)
    HttpSendRequestW(Handle h, const u16 *headers, u32 n, const void *body, u32 size) {
    if (n == UINT32_MAX)
        return fail(87);
    return WinHttpSendRequest(h, headers, n, body, size, size, 0) && WinHttpReceiveResponse(h, NULL);
}
int wxe_http_target(const u16 *input, u16 host[254], u16 *port, int *secure, u16 path[16385]);

Handle WIN(InternetOpenUrlW, 24)
    InternetOpenUrlW(Handle session, const u16 *url, const u16 *headers, u32 n, u32 flags, uintptr_t context) {
    // Synchronous GET. Accept cache and transport hints supported by the
    // shared worker, but no flag disabling certificate or hostname checks.
    if (flags & ~(0x80000000u | 0x04000000u | 0x00800000u | 0x00400000u | 0x00200000u |
                  0x80000u | 0x40000u | 0x200u | 0x100u))
        return fail(50);
    if ((!headers && n) || n == UINT32_MAX)
        return fail(87);
    u16 host[254], port;
    int secure;
    u16 *path = malloc(16385 * sizeof(u16));
    if (!path)
        return fail(8);
    u32 err = wxe_http_target(url, host, &port, &secure, path);
    if (!err && !secure && (flags & 0x800000u))
        err = 12005;
    Handle connection = 0, request = 0;
    if (!err) {
        connection = WinHttpConnect(session, host, port, 0);
        if (!connection)
            err = GetLastError();
    }
    if (connection) {
        // Request objects own a copy of the connection parameters.
        request = WinHttpOpenRequest(connection, NULL, path, NULL, NULL, NULL,
                                     (secure ? 0x800000u : 0) | (flags & 0x100));
        if (!request)
            err = GetLastError();
        WinHttpCloseHandle(connection);
    }
    free(path);
    if (!request)
        return fail(err);
    if (!set_context(request, context))
        return 0;
    if (HttpSendRequestW(request, headers, n, NULL, 0))
        return request;
    err = GetLastError();
    WinHttpCloseHandle(request);
    return fail(err);
}

int WIN(InternetReadFile, 16) InternetReadFile(Handle h, void *data, u32 cap, u32 *done) {
    if (!done)
        return fail(87);
    *done = 0;
    return WinHttpReadData(h, data, cap, done);
}
int WIN(HttpQueryInfoA, 20) HttpQueryInfoA(Handle h, u32 code, void *out, u32 *size, u32 *index) {
    if (!size)
        return fail(87);
    if ((code & 65535) == 65535)
        return fail(50);
    if (code & 0x20000000)
        return WinHttpQueryHeaders(h, code, NULL, out, size, index);
    u32 capacity = *size < MAX_HEADERS + 1 ? *size : MAX_HEADERS + 1;
    u32 bytes = capacity * 2;
    u16 *buffer = out && capacity ? malloc(bytes) : NULL;
    if (out && capacity && !buffer)
        return fail(8);
    int ok = WinHttpQueryHeaders(h, code, NULL, buffer, &bytes, index);
    u32 err = GetLastError();
    if (ok) {
        for (u32 i = 0; i <= bytes / 2; i++)
            ((unsigned char *)out)[i] = (unsigned char)buffer[i];
    }
    if (ok || err == 122)
        *size = bytes / 2;
    free(buffer);
    return ok ? 1 : fail(err);
}
