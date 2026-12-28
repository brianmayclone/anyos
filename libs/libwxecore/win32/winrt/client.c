// SPDX-License-Identifier: MIT
#include "client.h"
#include "key_credentials.h"
#include "text.h"
#include "web_ids.h"
typedef uintptr_t Handle;
Handle WinHttpOpen(const u16 *, u32, const u16 *, const u16 *, u32);
Handle WinHttpConnect(Handle, const u16 *, u16, u32);
Handle WinHttpOpenRequest(Handle, const u16 *, const u16 *, const u16 *, const u16 *, const u16 *const *, u32);
int WinHttpSetOption(Handle, u32, const void *, u32);
int WinHttpQueryOption(Handle, u32, void *, u32 *);
int WinHttpSendRequest(Handle, const u16 *, u32, const void *, u32, u32, uintptr_t);
int WinHttpReceiveResponse(Handle, void *);
int WinHttpQueryHeaders(Handle, u32, const u16 *, void *, u32 *, u32 *);
int WinHttpReadData(Handle, void *, u32, u32 *);
int WinHttpCloseHandle(Handle);
__declspec(dllimport) u32 GetLastError(void);
void *malloc(size_t);
void free(void *);
u32 WindowsDeleteString(void *);
u32 wxe_package_activation(const u16 *, u32, const void *, void **);
#define P (void *)
static const RtId factory_id = {0x35, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
static u32 failure(void) {
    u32 e = GetLastError();
    return 0x80070000u | (e ? e & 0xffff : 31);
}

// ---- The body of a response while it arrives
typedef struct { RtSource base; Handle connection, request; } Body;
static u32 body_read(RtSource *source, void *out, u32 cap, u32 *n) {
    Handle h = ((Body *)source)->request;
    if (!h) return RT_ABORTED;
    return WinHttpReadData(h, out, cap, n) ? 0 : failure();
}
static void body_stop(RtSource *source) {
    Handle h = __atomic_exchange_n(&((Body *)source)->request, 0, __ATOMIC_ACQ_REL);
    if (h) WinHttpCloseHandle(h);
}
static void body_close(RtSource *source) {
    body_stop(source);
    WinHttpCloseHandle(((Body *)source)->connection);
    free(source);
}

// ---- Filter
typedef struct { RtObject base; Handle session; u32 no_redirect, no_ui, raw, no_proxy, connections; } Filter;
#define FILTER(f) ((Filter *)(f)->owner)
static const u16 filter_name[] = L"Windows.Web.Http.Filters.HttpBaseProtocolFilter";
static void filter_drop(RtObject *o) {
    if (((Filter *)o)->session) WinHttpCloseHandle(((Filter *)o)->session);
}
static u32 uri_text(void *uri, u32 slot, void **out) {
    *out = NULL;
    return ((u32 (*)(void *, void **))(*(void *const *const *)uri)[slot])(uri, out);
}
// Joins the header lines. The worker writes the length of the body itself.
static int written_here(const char *line, u32 n) {
    static const char *const names[] = {"content-length", "transfer-encoding"};
    for (u32 i = 0; i < 2; ++i) {
        u32 k = 0;
        while (names[i][k] && k < n && (line[k] | 32) == names[i][k]) ++k;
        if (!names[i][k] && k < n && line[k] == ':') return 1;
    }
    return 0;
}
static u32 join(const char *a, const char *b, void **out) {
    const char *from[] = {a, b};
    u32 size = 1, used = 0;
    for (u32 i = 0; i < 2; ++i)
        for (const char *s = from[i]; s && *s; ++s) ++size;
    char *all = malloc(size);
    if (!all) return RT_MEMORY;
    for (u32 i = 0; i < 2; ++i) {
        const char *s = from[i];
        while (s && *s) {
            u32 n = 0;
            while (s[n] && s[n] != '\n') ++n;
            n += s[n] == '\n';
            if (!written_here(s, n)) {
                __builtin_memcpy(all + used, s, n);
                used += n;
            }
            s += n;
        }
    }
    u32 e = text_from_utf8(all, used, out);
    free(all);
    return e;
}
static u32 read_headers(Handle h, RtResponse *r, RtMap *content) {
    u32 size = 0;
    WinHttpQueryHeaders(h, 22, NULL, NULL, &size, NULL); // WINHTTP_QUERY_RAW_HEADERS_CRLF
    if (!size) return failure();
    u16 *raw = malloc((size_t)size + 2);
    if (!raw) return RT_MEMORY;
    if (!WinHttpQueryHeaders(h, 22, NULL, raw, &size, NULL)) {
        free(raw);
        return failure();
    }
    u32 n = size / 2, e = 0, first = 1;
    for (u32 at = 0; !e && at < n && raw[at];) {
        u32 end = at, colon = 0;
        while (end < n && raw[end] && raw[end] != '\r' && raw[end] != '\n') {
            if (raw[end] == ':' && !colon) colon = end;
            ++end;
        }
        if (first) { // HTTP/1.1 200 OK
            u32 spaces = 0, i = at;
            while (i < end && spaces < 2) spaces += raw[i++] == ' ';
            e = text_new(raw + i, end - i, &r->reason);
            first = 0;
        } else if (colon > at) {
            u32 value = colon + 1, stop = end;
            while (value < stop && (raw[value] == ' ' || raw[value] == 9)) ++value;
            while (stop > value && (raw[stop - 1] == ' ' || raw[stop - 1] == 9)) --stop;
            void *name, *text = NULL;
            char *plain = NULL;
            u32 k = 0;
            e = text_new(raw + at, colon - at, &name);
            if (!e) e = text_new(raw + value, stop - value, &text);
            if (!e) e = text_to_utf8(name, &plain, &k);
            if (!e) {
                e = rt_map_append(rt_content_name(plain, k) ? content : r->headers, name, text);
                if (e == RT_INVALID) e = 0; // One malformed line does not spoil the response.
            }
            free(plain);
            WindowsDeleteString(name);
            WindowsDeleteString(text);
        }
        at = end;
        while (at < n && (raw[at] == '\r' || raw[at] == '\n')) ++at;
    }
    free(raw);
    return e;
}
// After a redirect the request names the address that has answered.
static void follow(Handle h, RtRequest *request) {
    static const u16 uri[] = L"Windows.Foundation.Uri";
    static const RtId making = {0x44a9796f, 0x723e, 0x4fdf, {0xa2, 0x18, 0x03, 0x3e, 0x75, 0xb0, 0xc0, 0x84}};
    u32 size = 0;
    WinHttpQueryOption(h, 34, NULL, &size); // WINHTTP_OPTION_URL
    u16 *raw = size ? malloc((size_t)size + 2) : NULL;
    void *text = NULL, *factory, *next = NULL;
    if (raw && WinHttpQueryOption(h, 34, raw, &size) && !text_new(raw, size / 2, &text) &&
        !wxe_package_activation(uri, sizeof uri / 2 - 1, &making, &factory)) {
        if (!((u32 (*)(void *, void *, void **))(*(void *const *const *)factory)[6])(factory, text, &next) && next) {
            void *old = __atomic_exchange_n(&request->uri, next, __ATOMIC_ACQ_REL);
            rt_drop(old);
        }
        rt_drop(factory);
    }
    WindowsDeleteString(text);
    free(raw);
}
static u32 answer(RtAsync *a, RtRequest *request, Handle connection, Handle h, void **out) {
    u32 status = 0, size = 4;
    if (!WinHttpQueryHeaders(h, 19 | 0x20000000u, NULL, &status, &size, NULL)) return failure();
    RtResponse *r = rt_response(status);
    if (!r) return RT_MEMORY;
    r->source = RT_FROM_NETWORK;
    rt_keep(r->request = &request->base.face[0]);
    Body *body = malloc(sizeof *body);
    void *stream = NULL;
    u32 e = RT_MEMORY;
    if (body) {
        *body = (Body){{body_read, body_close, body_stop}, 0, 0};
        e = rt_stream(&body->base, 1, &stream);
    }
    RtContent *c = e ? NULL : rt_content_from_stream(stream);
    rt_drop(stream);
    if (!e && !c) e = RT_MEMORY;
    if (c) {
        r->content = &c->base.face[0];
        e = read_headers(h, r, c->headers);
        follow(h, request);
    }
    // From here on the stream owns the connection, unless a cancel took it.
    if (!e && !__atomic_exchange_n(&a->args[2], NULL, __ATOMIC_ACQ_REL)) e = RT_ABORTED;
    if (e) {
        rt_release(&r->base.face[0]);
        return e;
    }
    body->connection = connection;
    body->request = h;
    return rt_give(&r->base, out);
}
static u32 send_work(RtAsync *a) {
    Filter *f = a->args[0];
    RtRequest *r = rt_request_of(a->args[1]);
    void *host, *path = NULL, *query = NULL, *scheme = NULL, *method = NULL, *lines = NULL, *target = NULL;
    char *own = NULL, *more = NULL;
    u8 *data = NULL;
    u32 length = 0, n, k;
    int port = 0;
    if (!r || !r->uri) return RT_INVALID;
    void *uri = r->uri;
    rt_keep(uri);
    u32 e = uri_text(uri, 11, &host);
    if (!e) e = uri_text(uri, 13, &path);
    if (!e) e = uri_text(uri, 14, &query);
    if (!e) e = uri_text(uri, 17, &scheme);
    if (!e) e = ((u32 (*)(void *, int *))(*(void *const *const *)uri)[19])(uri, &port);
    rt_drop(uri);
    const u16 *s = text_units(scheme, &n);
    int secure = text_is(s, n, L"https");
    if (!e && !secure && !text_is(s, n, L"http")) e = RT_INVALID;
    if (!e) e = rt_method_text(r->method, &method);
    if (!e) e = rt_map_wire(r->headers, &own, &n);
    if (!e && r->content) e = rt_content_send(r->content, a, &data, &length, &more);
    if (!e) e = join(own, more, &lines);
    if (!e) { // path and query in one
        const u16 *x = text_units(path, &n), *y = text_units(query, &k);
        u16 *both = malloc(((size_t)n + k + 1) * 2);
        if (both) {
            __builtin_memcpy(both, x, n * 2);
            __builtin_memcpy(both + n, y, k * 2);
            e = text_new(both, n + k, &target);
            free(both);
        } else e = RT_MEMORY;
    }
    Handle connection = 0, h = 0;
    if (!e) {
        connection = WinHttpConnect(f->session, text_units(host, &n), (u16)port, 0);
        if (connection)
            h = WinHttpOpenRequest(connection, text_units(method, &n), text_units(target, &k), NULL, NULL, NULL,
                                   secure ? 0x800000 : 0);
        if (!h) e = failure();
    }
    u32 off = 2; // WINHTTP_DISABLE_REDIRECTS
    if (!e && f->no_redirect && !WinHttpSetOption(h, 63, &off, 4)) e = failure();
    if (h) __atomic_store_n(&a->args[2], (void *)h, __ATOMIC_RELEASE);
    if (!e && !rt_canceled(a)) {
        const u16 *head = text_units(lines, &n);
        if (!WinHttpSendRequest(h, n ? head : NULL, n, length ? data : NULL, length, length, 0) ||
            !WinHttpReceiveResponse(h, NULL))
            e = failure();
        if (!e) e = answer(a, r, connection, h, &a->object);
        if (!e) connection = 0;
    }
    if (rt_canceled(a) && !e && !a->object) e = RT_ABORTED;
    h = (Handle)__atomic_exchange_n(&a->args[2], NULL, __ATOMIC_ACQ_REL);
    if (h) WinHttpCloseHandle(h);
    if (connection) WinHttpCloseHandle(connection);
    free(own);
    free(more);
    free(data);
    WindowsDeleteString(host);
    WindowsDeleteString(path);
    WindowsDeleteString(query);
    WindowsDeleteString(scheme);
    WindowsDeleteString(method);
    WindowsDeleteString(lines);
    WindowsDeleteString(target);
    return e;
}
static void send_stop(RtAsync *a) {
    Handle h = (Handle)__atomic_exchange_n(&a->args[2], NULL, __ATOMIC_ACQ_REL);
    if (h) WinHttpCloseHandle(h);
}
static void send_clean(RtAsync *a) {
    rt_release(&((RtObject *)a->args[0])->face[0]);
    rt_drop(a->args[1]);
}
static u32 filter_send(RtFace *f, void *request, void **out) {
    if (!request || !out) return RT_POINTER;
    *out = NULL;
    if (!rt_request_of(request)) return RT_INVALID;
    RtAsync *a = rt_async(RT_RESPONSE, send_work);
    if (!a) return RT_MEMORY;
    rt_retain(f);
    rt_keep(request);
    a->args[0] = f->owner;
    a->args[1] = request;
    a->stop = send_stop;
    a->clean = send_clean;
    return rt_start(a, 1, out);
}
#define SWITCH(id, field, inverted) \
    static u32 get_##id(RtFace *f, u8 *out) { return out ? (*out = (FILTER(f)->field != 0) != inverted, 0) : RT_POINTER; } \
    static u32 put_##id(RtFace *f, u8 v) { return FILTER(f)->field = (v != 0) != inverted, 0; }
SWITCH(redirect, no_redirect, 1)
SWITCH(ui, no_ui, 1)
SWITCH(unpack, raw, 1)
SWITCH(proxy, no_proxy, 1)
static u32 get_connections(RtFace *f, u32 *out) { return out ? (*out = FILTER(f)->connections, 0) : RT_POINTER; }
static u32 put_connections(RtFace *f, u32 v) { return v ? (FILTER(f)->connections = v, 0) : RT_INVALID; }
// No certificate error can be ignored, and there is no store of cookies or
// credentials to hand out. Callers learn that instead of getting a dummy.
static u32 missing(RtFace *f, void **out) {
    (void)f;
    if (!out) return RT_POINTER;
    *out = NULL;
    return RT_NOT_IMPLEMENTED;
}
static u32 none(RtFace *f, void **out) { return (void)f, out ? (*out = NULL, 0) : RT_POINTER; }
static u32 only_none(RtFace *f, void *v) { return (void)f, v ? RT_NOT_IMPLEMENTED : 0; }
static u32 nothing(RtFace *f) { return (void)f, 0; }
static void *const filter_methods[] = {RT_BASE, P get_redirect, P put_redirect, P get_ui, P put_ui, P get_unpack, P put_unpack,
    P missing, P missing, P none, P only_none, P missing, P get_connections, P put_connections, P none, P only_none,
    P none, P only_none, P get_proxy, P put_proxy};
static void *const sending[] = {RT_BASE, P filter_send};
static void *const closing[] = {RT_BASE, P nothing};
static const RtClass filter_class = {filter_name, sizeof(Filter), 3,
    {{&id_IHttpBaseProtocolFilter, filter_methods}, {&id_IHttpFilter, sending}, {&id_IClosable, closing}}, filter_drop};
static u32 filter_new(RtFace *f, void **out) {
    (void)f;
    if (!out) return RT_POINTER;
    *out = NULL;
    Filter *made = (Filter *)rt_new(&filter_class);
    if (!made) return RT_MEMORY;
    made->connections = 6;
    if ((made->session = WinHttpOpen(NULL, 0, NULL, NULL, 0))) return rt_give(&made->base, out);
    u32 e = failure();
    rt_release(&made->base.face[0]);
    return e;
}

// ---- Client
typedef struct { RtObject base; void *filter; RtMap *headers; } Client;
#define CLIENT(f) ((Client *)(f)->owner)
static const u16 client_name[] = L"Windows.Web.Http.HttpClient";
static void client_drop(RtObject *o) {
    rt_drop(((Client *)o)->filter);
    if (((Client *)o)->headers) rt_release(&((Client *)o)->headers->base.face[0]);
}
static u32 client_work(RtAsync *a) {
    Client *c = a->args[0];
    void *op, *got = NULL;
    RtRequest *request = rt_request_of(a->args[1]);
    u32 kind = a->values[1];
    u32 e = rt_map_merge(request->headers, c->headers);
    if (!e) e = ((u32 (*)(void *, void *, void **))(*(void *const *const *)c->filter)[6])(c->filter, a->args[1], &op);
    if (e) return e;
    e = rt_wait(op, a, &got);
    rt_drop(op);
    if (e) return e;
    if (kind == RT_RESPONSE && a->values[0]) { // HttpCompletionOption.ResponseHeadersRead
        a->object = got;
        return 0;
    }
    RtResponse *r = rt_response_of(got);
    RtFace *body = r ? r->content : NULL;
    if (!r) e = RT_NOT_IMPLEMENTED;
    else if (kind != RT_RESPONSE && (r->status < 200 || r->status > 299)) e = 0x80190000u | r->status;
    void *next = NULL;
    if (!e && body) {
        u32 slot = kind == RT_TEXT ? 10 : kind == RT_BUFFER ? 8 : kind == RT_STREAM ? 9 : 7;
        uint64_t count;
        e = ((u32 (*)(void *, void **))body->methods[slot])(body, &next);
        if (!e) e = rt_wait(next, a, kind == RT_RESPONSE ? (void *)&count : (void *)&a->object);
        rt_drop(next);
    }
    if (!e && kind == RT_RESPONSE) a->object = got;
    else rt_drop(got);
    return e;
}
static u32 client_send(RtFace *f, void *request, u32 option, RtResult kind, void **out) {
    if (!out) return RT_POINTER;
    *out = NULL;
    if (!request) return RT_POINTER;
    if (option > 1 || !rt_request_of(request)) return RT_INVALID;
    RtAsync *a = rt_async(kind, client_work);
    if (!a) return RT_MEMORY;
    rt_retain(f);
    rt_keep(request);
    a->args[0] = f->owner;
    a->args[1] = request;
    a->values[0] = option;
    a->values[1] = kind;
    a->clean = send_clean;
    return rt_start(a, 1, out);
}
static u32 client_simple(RtFace *f, const char *method, void *uri, void *content, u32 option, RtResult kind, void **out) {
    if (!out) return RT_POINTER;
    *out = NULL;
    if (!uri) return RT_POINTER;
    RtRequest *r = rt_request(method, uri, content);
    if (!r) return RT_MEMORY;
    u32 e = client_send(f, &r->base.face[0], option, kind, out);
    rt_release(&r->base.face[0]);
    return e;
}
static u32 do_delete(RtFace *f, void *u, void **o) { return client_simple(f, "DELETE", u, NULL, 0, RT_RESPONSE, o); }
static u32 do_get(RtFace *f, void *u, void **o) { return client_simple(f, "GET", u, NULL, 0, RT_RESPONSE, o); }
static u32 do_get_with(RtFace *f, void *u, u32 option, void **o) { return client_simple(f, "GET", u, NULL, option, RT_RESPONSE, o); }
static u32 do_buffer(RtFace *f, void *u, void **o) { return client_simple(f, "GET", u, NULL, 0, RT_BUFFER, o); }
static u32 do_stream(RtFace *f, void *u, void **o) { return client_simple(f, "GET", u, NULL, 0, RT_STREAM, o); }
static u32 do_text(RtFace *f, void *u, void **o) { return client_simple(f, "GET", u, NULL, 0, RT_TEXT, o); }
static u32 do_post(RtFace *f, void *u, void *c, void **o) { return client_simple(f, "POST", u, c, 0, RT_RESPONSE, o); }
static u32 do_put(RtFace *f, void *u, void *c, void **o) { return client_simple(f, "PUT", u, c, 0, RT_RESPONSE, o); }
static u32 do_send(RtFace *f, void *r, void **o) { return client_send(f, r, 0, RT_RESPONSE, o); }
static u32 do_send_with(RtFace *f, void *r, u32 option, void **o) { return client_send(f, r, option, RT_RESPONSE, o); }
static u32 client_headers(RtFace *f, void **out) {
    if (!out) return RT_POINTER;
    rt_keep(*out = &CLIENT(f)->headers->base.face[0]);
    return 0;
}
static void *const client_methods[] = {RT_BASE, P do_delete, P do_get, P do_get_with, P do_buffer, P do_stream, P do_text,
    P do_post, P do_put, P do_send, P do_send_with, P client_headers};
static const RtClass client_class = {client_name, sizeof(Client), 2,
    {{&id_IHttpClient, client_methods}, {&id_IClosable, closing}}, client_drop};
static u32 client_with(RtFace *f, void *filter, void **out) {
    (void)f;
    if (!filter || !out) return RT_POINTER;
    *out = NULL;
    Client *c = (Client *)rt_new(&client_class);
    if (!c) return RT_MEMORY;
    u32 e = rt_ask(filter, &id_IHttpFilter, &c->filter);
    if (e) c->filter = NULL;
    else if (!(c->headers = rt_map(MAP_REQUEST))) e = RT_MEMORY;
    if (e) rt_release(&c->base.face[0]);
    return e ? e : rt_give(&c->base, out);
}
static u32 client_new(RtFace *f, void **out) {
    void *filter;
    if (!out) return RT_POINTER;
    *out = NULL;
    u32 e = filter_new(NULL, &filter);
    if (e) return e;
    e = client_with(f, filter, out);
    rt_drop(filter);
    return e;
}

// ---- Activation
static void *const client_active[] = {RT_BASE, P client_new}, *const client_making[] = {RT_BASE, P client_with};
static void *const filter_active[] = {RT_BASE, P filter_new};
static const RtClass factories[] = {
    {client_name, sizeof(RtObject), 2, {{&factory_id, client_active}, {&id_IHttpClientFactory, client_making}}, NULL},
    {filter_name, sizeof(RtObject), 1, {{&factory_id, filter_active}}, NULL},
};
u32 rt_client_activation(const u16 *name, u32 length, const RtId *id, void **out) {
    for (u32 i = 0; i < 2; ++i) {
        if (!text_is(name, length, factories[i].name)) continue;
        if (!id) return i ? filter_new(NULL, out) : client_new(NULL, out);
        RtObject *o = rt_new(&factories[i]);
        if (!o) return RT_MEMORY;
        u32 e = rt_query(&o->face[0], id, out);
        rt_release(&o->face[0]);
        return e;
    }
    return 0x80040154u;
}
u32 rt_web_activation(const u16 *name, u32 length, const RtId *id, void **out) {
    static u32 (*const areas[])(const u16 *, u32, const RtId *, void **) = {rt_client_activation, rt_message_activation,
        rt_content_activation, rt_headers_activation, rt_streams_activation, rt_key_credentials_activation};
    u32 e = 0x80040154u;
    for (u32 i = 0; e == 0x80040154u && i < sizeof areas / sizeof *areas; ++i) e = areas[i](name, length, id, out);
    return e;
}
