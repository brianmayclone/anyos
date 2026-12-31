// SPDX-License-Identifier: MIT
// Internet settings are local to the current WXE user. A query never
// evaluates an auto-config script or connects to a proxy.
#include "dispatcher.h"
typedef uintptr_t Handle;
#ifdef _M_IX86
#define WxeHttpStart(in, out) wxe_call(0x2ad, in, out, 0, 0)
static u32 WxeCurrentPrincipal(u32 *out) { return wxe_call(0x2aa, (uintptr_t)out, 0, 0, 0); }
void *malloc(size_t);
void free(void *);
#else
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
DISPATCH_IMPORT u32 WxeHttpStart(u32, u32);
DISPATCH_IMPORT u32 WxeCurrentPrincipal(u32 *);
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
int WIN(WinHttpCheckPlatform, 0) WinHttpCheckPlatform(void) { return 1; }
// There is no proxy for the whole computer, and none can be set.
typedef struct { u32 access; u16 *proxy, *bypass; } DefaultProxy;
int WIN(WinHttpGetDefaultProxyConfiguration, 4) WinHttpGetDefaultProxyConfiguration(DefaultProxy *out) {
    if (!out) return fail(87);
    *out = (DefaultProxy){.access = 1}; // WINHTTP_ACCESS_TYPE_NO_PROXY
    return 1;
}
int WIN(WinHttpSetDefaultProxyConfiguration, 4) WinHttpSetDefaultProxyConfiguration(const DefaultProxy *in) {
    if (!in || (in->access != 1 && (in->access != 3 || !in->proxy))) return fail(87);
    return in->access == 1 ? 1 : fail(50);
}
// Nothing announces a configuration script by DHCP or DNS here.
int WIN(WinHttpDetectAutoProxyConfigUrl, 8) WinHttpDetectAutoProxyConfigUrl(u32 flags, u16 **url) {
    if (!url || !flags || (flags & ~3u)) return fail(87);
    *url = NULL;
    return fail(12180); // ERROR_WINHTTP_AUTODETECTION_FAILED
}
// The date form of HTTP: "Thu, 24 Dec 2026 08:09:10 GMT"
typedef struct { u16 year, month, weekday, day, hour, minute, second, milliseconds; } HttpTime;
static const char day_names[] = "SunMonTueWedThuFriSat", month_names[] = "JanFebMarAprMayJunJulAugSepOctNovDec";
DISPATCH_IMPORT int __stdcall SystemTimeToFileTime(const HttpTime *, int64_t *);
DISPATCH_IMPORT int __stdcall FileTimeToSystemTime(const int64_t *, HttpTime *);
int WIN(WinHttpTimeFromSystemTime, 8) WinHttpTimeFromSystemTime(const HttpTime *t, u16 *out) {
    int64_t ticks;
    HttpTime v;
    if (!t || !out) return fail(87);
    if (!SystemTimeToFileTime(t, &ticks) || !FileTimeToSystemTime(&ticks, &v)) return 0; // finds the weekday
    static const char form[] = "www, dd mmm yyyy hh:nn:ss GMT";
    for (u32 i = 0; i < sizeof form; ++i) out[i] = (u16)form[i];
    for (u32 i = 0; i < 3; ++i) {
        out[i] = (u16)day_names[3 * v.weekday + i];
        out[8 + i] = (u16)month_names[3 * (v.month - 1) + i];
    }
    const u16 parts[][2] = {{5, v.day}, {17, v.hour}, {20, v.minute}, {23, v.second}, {12, v.year / 100}, {14, v.year % 100}};
    for (u32 i = 0; i < 6; ++i) {
        out[parts[i][0]] = (u16)('0' + parts[i][1] / 10 % 10);
        out[parts[i][0] + 1] = (u16)('0' + parts[i][1] % 10);
    }
    return 1;
}
static u32 name_index(const u16 *s, const char *names, u32 count) {
    for (u32 i = 0; i < count; ++i)
        if ((s[0] | 32) == (names[3 * i] | 32) && (s[1] | 32) == names[3 * i + 1] && (s[2] | 32) == names[3 * i + 2]) return i;
    return UINT32_MAX;
}
int WIN(WinHttpTimeToSystemTime, 8) WinHttpTimeToSystemTime(const u16 *s, HttpTime *t) {
    u32 n = 0, digits[14] = {0}, used = 0, month;
    if (!s || !t) return fail(87);
    while (n < 30 && s[n]) ++n;
    if (n != 29 || s[3] != ',' || s[19] != ':' || s[22] != ':') return fail(87);
    for (u32 i = 5; i < 25; ++i) {
        if (i == 7 || (i > 7 && i < 12) || i == 16 || i == 19 || i == 22) continue;
        const u32 d = s[i] - (u32)'0';
        if (d > 9) return fail(87);
        digits[used++] = d;
    }
    const u32 weekday = name_index(s, day_names, 7);
    month = name_index(s + 8, month_names, 12);
    if (weekday > 6 || month > 11) return fail(87);
#define TWO(i) (digits[i] * 10 + digits[(i) + 1])
    HttpTime v = {(u16)(TWO(2) * 100 + TWO(4)), (u16)(month + 1), (u16)weekday, (u16)TWO(0),
                  (u16)TWO(6), (u16)TWO(8), (u16)TWO(10), 0};
#undef TWO
    int64_t ticks;
    if (!SystemTimeToFileTime(&v, &ticks)) return 0;
    *t = v;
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
DISPATCH_IMPORT Handle __stdcall CreateEventW(void *, int, int, const u16 *);
DISPATCH_IMPORT int __stdcall SetEvent(Handle);
DISPATCH_IMPORT u32 __stdcall WaitForSingleObject(Handle, u32);
DISPATCH_IMPORT Handle __stdcall CreateThread(void *, size_t, u32(__stdcall *)(void *), void *, u32, u32 *);

typedef void(__stdcall *Notify)(Handle, uintptr_t, u32, void *, u32);
enum { SESSION = 1, CONNECTION, REQUEST, SLOTS = 1024, MAX_HEADERS = 65536 };
typedef struct {
    Handle id, parent, rx;
    u32 kind, flags, access, timeouts[4], whole, mask, disabled, secure_protocols;
    u32 fault; // WINHTTP_CALLBACK_STATUS_FLAG of the last secure failure
    Notify notify, internet_notify;
    uintptr_t context;
    unsigned short port;
    // busy is a short lock for properties. pending covers one network
    // operation and calls a completion callback. Each keeps the object alive.
    int busy, pending, calls, closed, sent, received, eof;
    char *agent, *host, *method, *path, *headers, *response, *authorization;
    u32 status, remaining;
    u32 security, logon, retries, passport, protocols, redirect, redirects;
    // Request body: tx stays open until all of total has been written.
    // Then it waits in spare for the end of the answer, see http_pool.h.
    Handle tx, spare;
    u32 total, written, saved_size;
    unsigned char *saved;
    // An asynchronous request owns one thread. It runs the operations in
    // order, makes every completion callback and finally frees the object.
    Handle wake;
    int threaded;
    u32 op, op_size, *op_out;
    void *op_data;
    // WinHTTP cookies belong to a session, WinINet cookies to the process.
    Handle jar;
    // WinINet objects: request flags, credentials for a Basic challenge and
    // whether completion reports the handle of InternetOpenUrl.
    int internet, ansi, op_handle;
    u32 inet_flags, decoding;
    struct HttpDecoder *decoder;
    char *user, *password;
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
enum { INET_SENDING = 30, INET_SENT = 31, INET_RECEIVING = 40, INET_RECEIVED = 41,
       INET_CREATED = 60, INET_CLOSING = 70, INET_COMPLETE = 100, INET_REDIRECT = 110 };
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
static void hang_up(Http *p) {
    if (p->tx)
        CloseHandle(p->tx);
    if (p->rx)
        CloseHandle(p->rx);
    if (p->spare)
        CloseHandle(p->spare);
    p->tx = p->rx = p->spare = 0;
}
#include "http_cookies.h"
static void reset_decoder(Http *p);
static void dispose(Http *p) {
    reset_decoder(p);
    hang_up(p);
    if (p->kind == SESSION && p->jar)
        forget_cookies(p->jar, 1);
    if (p->wake)
        CloseHandle(p->wake);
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
    free(p->authorization);
    free(p->saved);
    free(p->user);
    free(p->password);
    free(p);
}
static Http *get(Handle h, u32 kind) {
    for (;;) {
        enter();
        Http *p = table[h % SLOTS];
        u32 e = (!p || p->id != h) ? 6 : (kind && kind != p->kind) ? 12018 : 0;
        int wait = !e && p->busy;
        if (!e && !wait)
            p->busy = 1;
        leave();
        if (e) {
            fail(e);
            return NULL;
        }
        if (!wait)
            return p;
        Sleep(0);
    }
}
// Whoever clears the last claim on a closed object frees it. The thread of
// an asynchronous request does that itself.
static void drop(Http *p, int *claim) {
    enter();
    --*claim;
    int last = p->closed && !p->busy && !p->pending && !p->calls && !p->threaded;
    leave();
    if (last)
        dispose(p);
}
// Success also sets the last error. Callers read it after getting a handle.
static int finish(Http *p, u32 error) {
    drop(p, &p->busy);
    SetLastError(error);
    return !error;
}
static Http *begin(Handle h) {
    Http *p = get(h, REQUEST);
    if (!p)
        return NULL;
    if (p->pending) {
        finish(p, 12019);
        return NULL;
    }
    p->pending = 1;
    drop(p, &p->busy);
    return p;
}
static int end(Http *p, u32 error) {
    drop(p, &p->pending);
    SetLastError(error);
    return !error;
}
static void created(Http *p) {
    Notify cb = (p->mask & 0x400) ? p->notify : NULL; // STATUS_HANDLE_CREATED
    Handle id = p->id;
    if (cb && p->parent)
        cb(p->parent, p->context, 0x400, &id, sizeof id);
}
static Handle publish(Http *p) {
    enter();
    for (unsigned i = 0; i < SLOTS; i++)
        if (!table[i]) {
            Handle h = 0x5b000000 | ((++generation & 0x3fff) << 10) | i;
            p->id = h;
            if (p->kind == SESSION && !p->internet)
                p->jar = h;
            table[i] = p;
            leave();
            created(p);
            SetLastError(0);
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
    int last = !p->busy && !p->pending && !p->calls && !p->threaded;
    if (p->threaded)
        SetEvent(p->wake);
    leave();
    if (last)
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
    *p = (Http){.kind = kind, .timeouts = {UINT32_MAX, 60000, 30000, 30000}, .whole = UINT32_MAX, .secure_protocols = 0x800,
                 .logon = 0, .retries = 5, .redirect = 2, .redirects = 10};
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
        p->security = parent->security;
        p->logon = parent->logon;
        p->retries = parent->retries;
        p->passport = parent->passport;
        p->protocols = parent->protocols;
        p->redirect = parent->redirect;
        p->redirects = parent->redirects;
        p->jar = parent->jar;
        p->internet = parent->internet;
        p->decoding = parent->decoding;
        p->ansi = parent->ansi;
        if (parent->user && parent->password) {
            p->user = duplicate(parent->user);
            p->password = duplicate(parent->password);
        }
        __builtin_memcpy(p->timeouts, parent->timeouts, sizeof p->timeouts);
        p->whole = parent->whole;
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
static Handle open_session(const u16 *agent, u32 access, u32 flags, int internet, int ansi) {
    Http *p = create(SESSION, NULL);
    if (!p)
        return fail(8);
    if (agent && !(p->agent = ascii(agent, UINT32_MAX, 4096, 0))) {
        dispose(p);
        return fail(87);
    }
    p->access = access;
    p->flags = flags;
    p->internet = internet;
    p->ansi = ansi;
    if (internet)
        p->redirect = 1;
    return publish(p);
}
Handle WIN(WinHttpOpen, 20)
    WinHttpOpen(const u16 *agent, u32 access, const u16 *proxy, const u16 *bypass, u32 flags) {
    if ((access != 0 && access != 1 && access != 4) || proxy || bypass ||
        (flags && flags != 0x10000000 && flags != 0x30000000))
        return fail(50);
    return open_session(agent, access, flags, 0, 0);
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
Handle WIN(WinHttpOpenRequest, 28)
    WinHttpOpenRequest(Handle h, const u16 *verb, const u16 *path, const u16 *version, const u16 *referer,
                       const u16 *const *accept, u32 flags) {
    // SECURE, REFRESH and the escape flags. Paths are sent as given.
    if (flags & ~0x8001ccu)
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
    int e = (!p->method || !p->path) ? 87 : 0;
    if (!e && p->path[0] != '/') {
        size_t n = length(p->path) + 1;
        char *rooted = malloc(n + 1);
        if (rooted) {
            rooted[0] = '/';
            __builtin_memcpy(rooted + 1, p->path, n);
            free(p->path);
            p->path = rooted;
        } else
            e = 8;
    }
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
// The other limits only count while nothing arrives. This one ends an exchange
// in any case, for callers that cannot wait on a slow server.
int wxe_http_limit(Handle h, u32 ms) {
    Http *p = get(h, 0);
    if (!p)
        return 0;
    p->whole = ms;
    return finish(p, 0);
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
#include "http_headers.h"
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
    if (!data && opt != 47)
        return fail(87);
    Http *p = get(h, 0);
    if (!p)
        return 0;
    if (opt == 47) // No client certificate is ever sent.
        return finish(p, data ? 50 : p->kind == REQUEST ? 0 : 12018);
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
    else if (opt == 4)
        p->retries = value;
    else if (opt == 31 && !(value & ~0x3300u))
        p->security = value; // The native worker always validates fully.
    else if (opt == 77 && value <= 2)
        p->logon = value;
    else if (opt == 83 && (!value || value == 0x10000000))
        p->passport = value;
    else if (opt == 88 && value <= 2)
        p->redirect = value;
    else if (opt == 89 && value)
        p->redirects = value;
    else if (opt == 133 && !(value & ~3u))
        p->protocols = value; // HTTP/2 and 3 are offers. HTTP/1.1 is used.
    else
        return finish(p, opt == 31 || opt == 77 || opt == 83 || opt == 88 || opt == 89 ? 87 : 12009);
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
    if (opt == 4)
        field = &p->retries;
    if (opt == 77)
        field = &p->logon;
    if (opt == 83)
        field = &p->passport;
    if (opt == 88)
        field = &p->redirect;
    if (opt == 89)
        field = &p->redirects;
    u32 value;
    if (opt == 31) {
        value = p->security | ((p->flags & 0x800000) ? 1 : 0); // SECURITY_FLAG_SECURE
        field = &value;
    }
    if (opt == 134) {
        value = 0; // The response came over HTTP/1.1.
        field = &value;
    }
    if (field)
        return finish(p, copy_out(field, 4, out, size));
    if (opt == 41)
        return finish(p, wide_out(p->agent, (u32)length(p->agent), out, size));
    if (opt == 34) {
        char *url = p->kind == REQUEST ? request_url(p) : NULL;
        if (!url)
            return finish(p, p->kind == REQUEST ? 8 : 12018);
        u32 e = wide_out(url, (u32)length(url), out, size);
        free(url);
        return finish(p, e);
    }
    if (opt == 21 || opt == 45)
        return finish(p, copy_out(opt == 21 ? &p->parent : &p->context, sizeof(Handle), out, size));
    return finish(p, 12009);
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
#include "http_transfer.h"

#include "http_internet.h"
