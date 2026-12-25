// SPDX-License-Identifier: MIT
#include "message.h"
#include "text.h"
#include "web_ids.h"
u32 WindowsDeleteString(void *);
u32 WindowsDuplicateString(void *, void **);
#define P (void *)
static const RtId factory_id = {0x35, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
static u32 get(void *object, void **out) {
    if (!out) return RT_POINTER;
    rt_keep(*out = object);
    return 0;
}
static u32 put(void **slot, void *object) {
    rt_keep(object);
    void *old = __atomic_exchange_n(slot, object, __ATOMIC_ACQ_REL);
    rt_drop(old);
    return 0;
}
static u32 nothing(RtFace *f) { return (void)f, 0; }
static void *const closing[] = {RT_BASE, P nothing};

// ---- Method
typedef struct { RtObject base; void *name; } Method;
static const u16 method_name[] = L"Windows.Web.Http.HttpMethod";
static void method_drop(RtObject *o) { WindowsDeleteString(((Method *)o)->name); }
static u32 method_text(RtFace *f, void **out) {
    return out ? WindowsDuplicateString(((Method *)f->owner)->name, out) : RT_POINTER;
}
static void *const method_methods[] = {RT_BASE, P method_text};
static const RtClass method_class = {method_name, sizeof(Method), 2,
    {{&id_IHttpMethod, method_methods}, {&id_IStringable, method_methods}}, method_drop};
static u32 method_new(RtFace *f, void *name, void **out) {
    (void)f;
    u32 n;
    if (!out) return RT_POINTER;
    *out = NULL;
    const u16 *s = text_units(name, &n);
    if (!n || n > 32) return RT_INVALID;
    for (u32 i = 0; i < n; ++i)
        if (!((s[i] | 32) >= 'a' && (s[i] | 32) <= 'z') && s[i] != '-') return RT_INVALID;
    Method *m = (Method *)rt_new(&method_class);
    if (!m) return RT_MEMORY;
    u32 e = WindowsDuplicateString(name, &m->name);
    if (e) rt_release(&m->base.face[0]);
    return e ? e : rt_give(&m->base, out);
}
static u32 method_plain(const char *name, void **out) {
    void *text;
    u32 n = 0;
    if (!out) return RT_POINTER;
    *out = NULL;
    while (name[n]) ++n;
    u32 e = text_from_utf8(name, n, &text);
    if (!e) e = method_new(NULL, text, out);
    WindowsDeleteString(text);
    return e;
}
u32 rt_method_text(void *method, void **out) {
    return ((u32 (*)(void *, void **))(*(void *const *const *)method)[6])(method, out);
}
#define METHOD(id, name) static u32 method_##id(RtFace *f, void **out) { return (void)f, method_plain(name, out); }
METHOD(delete, "DELETE") METHOD(get, "GET") METHOD(head, "HEAD") METHOD(options, "OPTIONS")
METHOD(patch, "PATCH") METHOD(post, "POST") METHOD(put, "PUT")
static void *const method_making[] = {RT_BASE, P method_new};
static void *const method_statics[] = {RT_BASE, P method_delete, P method_get, P method_head, P method_options,
    P method_patch, P method_post, P method_put};

// ---- Request
#define REQUEST(f) ((RtRequest *)(f)->owner)
static const u16 request_name[] = L"Windows.Web.Http.HttpRequestMessage";
static void request_drop(RtObject *o) {
    RtRequest *r = (RtRequest *)o;
    rt_drop(r->content);
    rt_drop(r->method);
    rt_drop(r->uri);
    if (r->headers) rt_release(&r->headers->base.face[0]);
    if (r->properties) rt_release(&r->properties->base.face[0]);
}
static u32 request_content(RtFace *f, void **out) { return get(REQUEST(f)->content, out); }
static u32 request_set_content(RtFace *f, void *v) { return put(&REQUEST(f)->content, v); }
static u32 request_headers(RtFace *f, void **out) { return get(&REQUEST(f)->headers->base.face[0], out); }
static u32 request_method(RtFace *f, void **out) { return get(REQUEST(f)->method, out); }
static u32 request_set_method(RtFace *f, void *v) { return v ? put(&REQUEST(f)->method, v) : RT_POINTER; }
static u32 request_properties(RtFace *f, void **out) { return get(&REQUEST(f)->properties->base.face[0], out); }
static u32 request_uri(RtFace *f, void **out) { return get(REQUEST(f)->uri, out); }
static u32 request_set_uri(RtFace *f, void *v) { return put(&REQUEST(f)->uri, v); }
static u32 request_transport(RtFace *f, void **out) {
    (void)f;
    if (!out) return RT_POINTER;
    *out = NULL;
    return RT_NOT_IMPLEMENTED;
}
static u32 request_text(RtFace *f, void **out) {
    if (!out) return RT_POINTER;
    return rt_method_text(REQUEST(f)->method, out);
}
static void *const request_methods[] = {RT_BASE, P request_content, P request_set_content, P request_headers, P request_method,
    P request_set_method, P request_properties, P request_uri, P request_set_uri, P request_transport};
static void *const request_string[] = {RT_BASE, P request_text};
static const RtClass request_class = {request_name, sizeof(RtRequest), 3,
    {{&id_IHttpRequestMessage, request_methods}, {&id_IClosable, closing}, {&id_IStringable, request_string}}, request_drop};
RtRequest *rt_request(const char *method, void *uri, void *content) {
    RtRequest *r = (RtRequest *)rt_new(&request_class);
    if (!r) return NULL;
    r->headers = rt_map(MAP_REQUEST);
    r->properties = rt_map(MAP_OBJECTS);
    rt_keep(r->uri = uri);
    rt_keep(r->content = content);
    if (r->headers && r->properties && !method_plain(method, &r->method)) return r;
    rt_release(&r->base.face[0]);
    return NULL;
}
RtRequest *rt_request_of(void *message) {
    RtFace *f = message;
    return f && f->methods == request_methods ? REQUEST(f) : NULL;
}
static u32 request_new(RtFace *f, void **out) {
    (void)f;
    return out ? rt_give((RtObject *)rt_request("GET", NULL, NULL), out) : RT_POINTER;
}
static u32 request_with(RtFace *f, void *method, void *uri, void **out) {
    (void)f;
    if (!method || !uri || !out) return RT_POINTER;
    RtRequest *r = rt_request("GET", uri, NULL);
    if (r) put(&r->method, method);
    return rt_give((RtObject *)r, out);
}
static void *const request_active[] = {RT_BASE, P request_new};
static void *const request_making[] = {RT_BASE, P request_with};

// ---- Response
#define RESPONSE(f) ((RtResponse *)(f)->owner)
static const u16 response_name[] = L"Windows.Web.Http.HttpResponseMessage";
static void response_drop(RtObject *o) {
    RtResponse *r = (RtResponse *)o;
    rt_drop(r->content);
    rt_drop(r->request);
    WindowsDeleteString(r->reason);
    if (r->headers) rt_release(&r->headers->base.face[0]);
}
static u32 number(u32 value, u32 *out) { return out ? (*out = value, 0) : RT_POINTER; }
static u32 response_content(RtFace *f, void **out) { return get(RESPONSE(f)->content, out); }
static u32 response_set_content(RtFace *f, void *v) { return put(&RESPONSE(f)->content, v); }
static u32 response_headers(RtFace *f, void **out) { return get(&RESPONSE(f)->headers->base.face[0], out); }
static int good(const RtResponse *r) { return r->status >= 200 && r->status < 300; }
static u32 response_good(RtFace *f, u8 *out) { return out ? (*out = (u8)good(RESPONSE(f)), 0) : RT_POINTER; }
static u32 response_reason(RtFace *f, void **out) {
    return out ? WindowsDuplicateString(RESPONSE(f)->reason, out) : RT_POINTER;
}
static u32 response_set_reason(RtFace *f, void *v) {
    void *copy;
    u32 e = WindowsDuplicateString(v, &copy);
    if (e) return e;
    WindowsDeleteString(RESPONSE(f)->reason);
    RESPONSE(f)->reason = copy;
    return 0;
}
static u32 response_request(RtFace *f, void **out) { return get(RESPONSE(f)->request, out); }
static u32 response_set_request(RtFace *f, void *v) { return put(&RESPONSE(f)->request, v); }
static u32 response_source(RtFace *f, u32 *out) { return number(RESPONSE(f)->source, out); }
static u32 response_set_source(RtFace *f, u32 v) { return v < 3 ? (RESPONSE(f)->source = v, 0) : RT_INVALID; }
static u32 response_status(RtFace *f, u32 *out) { return number(RESPONSE(f)->status, out); }
static u32 response_set_status(RtFace *f, u32 v) { return v < 1000 ? (RESPONSE(f)->status = v, 0) : RT_INVALID; }
static u32 response_version(RtFace *f, u32 *out) { return number(RESPONSE(f)->version, out); }
static u32 response_set_version(RtFace *f, u32 v) { return v < 4 ? (RESPONSE(f)->version = v, 0) : RT_INVALID; }
static u32 response_ensure(RtFace *f, void **out) {
    if (!out) return RT_POINTER;
    *out = NULL;
    return good(RESPONSE(f)) ? get(f, out) : 0x80190000u | RESPONSE(f)->status;
}
static void *const response_methods[] = {RT_BASE, P response_content, P response_set_content, P response_headers, P response_good,
    P response_reason, P response_set_reason, P response_request, P response_set_request, P response_source, P response_set_source,
    P response_status, P response_set_status, P response_version, P response_set_version, P response_ensure};
static void *const response_string[] = {RT_BASE, P response_reason};
static const RtClass response_class = {response_name, sizeof(RtResponse), 3,
    {{&id_IHttpResponseMessage, response_methods}, {&id_IClosable, closing}, {&id_IStringable, response_string}}, response_drop};
RtResponse *rt_response(u32 status) {
    RtResponse *r = (RtResponse *)rt_new(&response_class);
    if (!r) return NULL;
    r->status = status;
    r->version = RT_HTTP11;
    if ((r->headers = rt_map(MAP_RESPONSE))) return r;
    rt_release(&r->base.face[0]);
    return NULL;
}
RtResponse *rt_response_of(void *message) {
    RtFace *f = message;
    return f && f->methods == response_methods ? RESPONSE(f) : NULL;
}
static u32 response_with(RtFace *f, u32 status, void **out) {
    (void)f;
    if (!out) return RT_POINTER;
    *out = NULL;
    return status < 1000 ? rt_give((RtObject *)rt_response(status), out) : RT_INVALID;
}
static u32 response_new(RtFace *f, void **out) { return response_with(f, 200, out); }
static void *const response_active[] = {RT_BASE, P response_new};
static void *const response_making[] = {RT_BASE, P response_with};

static const RtClass factories[] = {
    {method_name, sizeof(RtObject), 2, {{&id_IHttpMethodStatics, method_statics}, {&id_IHttpMethodFactory, method_making}}, NULL},
    {request_name, sizeof(RtObject), 2, {{&factory_id, request_active}, {&id_IHttpRequestMessageFactory, request_making}}, NULL},
    {response_name, sizeof(RtObject), 2, {{&factory_id, response_active}, {&id_IHttpResponseMessageFactory, response_making}}, NULL},
};
u32 rt_message_activation(const u16 *name, u32 length, const RtId *id, void **out) {
    for (u32 i = 0; i < 3; ++i) {
        if (!text_is(name, length, factories[i].name)) continue;
        if (!id) return i == 1 ? request_new(NULL, out) : i == 2 ? response_new(NULL, out) : RT_NOT_IMPLEMENTED;
        RtObject *o = rt_new(&factories[i]);
        if (!o) return RT_MEMORY;
        u32 e = rt_query(&o->face[0], id, out);
        rt_release(&o->face[0]);
        return e;
    }
    return 0x80040154u;
}
