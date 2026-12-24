// SPDX-License-Identifier: MIT
// A COM proxy and its stub from tables in MIDL's format, joined by a channel
// of the test itself. Exit 0, or the line that failed.
#include "windows_com_calc.h"

// Hands each message to the stub at once.
typedef struct { const H *vt; int refs, buffers; Object *stub; int broken; } Channel;
static u32 STD c_query(Channel *c, const void *iid, void **out) { (void)iid; ++c->refs; *out = c; return 0; }
static u32 STD c_add(Channel *c) { return (u32)++c->refs; }
static u32 STD c_release(Channel *c) { return (u32)--c->refs; }
static u32 STD c_get(Channel *c, Message *m, const void *iid) {
    CHECK(same(iid, calc));
    m->buffer = CoTaskMemAlloc(m->bytes + 1);
    ++c->buffers;
    return m->buffer ? 0 : 0x8007000eu;
}
static u32 STD c_drop(Channel *c, Message *m) { CoTaskMemFree(m->buffer); --c->buffers; m->buffer = 0; return 0; }
static u32 STD c_send(Channel *c, Message *m, u32 *status) {
    void *request = m->buffer;
    *status = 0;
    u32 hr = c->broken ? 0x800706bau : CALL(c->stub, 5, (void *, Message *, void *), m, c);
    if (!hr && m->buffer != request) { CoTaskMemFree(request); --c->buffers; }
    if (hr) c_drop(c, m); // a failed call owns no buffer any more
    return hr;
}
static u32 STD c_context(Channel *c, u32 *context, void **p) { (void)c; *context = 3; if (p) *p = 0; return 0; }
static u32 STD c_connected(Channel *c) { (void)c; return 0; }
static const H channel_methods[] = {(H)c_query, (H)c_add, (H)c_release, (H)c_get, (H)c_send, (H)c_drop,
                                    (H)c_context, (H)c_connected};

void __stdcall start(void) {
    set_offsets();
    check_dispatch((Object *)&hosting); // the reference for a proxy
    CHECK(server.refs == 1);
    CHECK(procedures[P4] == 0x33 && procedures[P5] == 0x33 && procedures[P6] == 0x33 && procedures[P7] == 0x33);
    Object *factory, *buffer, *proxy, *other;
    CHECK(NdrDllGetClassObject(unknown, psfactory, (void **)&factory, files, class, factory_space) == 0x80040111u && !factory);
    CHECK(NdrDllGetClassObject(class, calc, (void **)&factory, files, class, factory_space) == 0x80004002u);
    CHECK(!NdrDllGetClassObject(class, psfactory, (void **)&factory, files, class, factory_space));
    CHECK(NdrDllCanUnloadNow(factory_space) == 1);

    Channel channel = {channel_methods, 1, 0, 0, 0};
    CHECK(CALL(factory, 4, (void *, const void *, void *, void **), class, &server, (void **)&other) == 0x80004002u);
    CHECK(!CALL(factory, 4, (void *, const void *, void *, void **), calc, &server, (void **)&channel.stub));
    CHECK(server.refs == 2 && CALL(channel.stub, 7, (void *)) == 1);
    CHECK(!CALL(factory, 3, (void *, void *, const void *, void **, void **), 0, calc, (void **)&buffer, (void **)&proxy));

    int sum = 9;
    CHECK(CALL(proxy, 3, (void *, int, int, int *), 2, 3, &sum) == 0x80010108u && !sum); // no channel yet
    CHECK(!CALL(buffer, 3, (void *, void *), &channel) && channel.refs == 2);
    CHECK(!CALL(proxy, 3, (void *, int, int, int *), 40, -50, &sum) && sum == -10);
    CHECK(CALL(proxy, 3, (void *, int, int, int *), 1, 1, 0) == 0x800706f4u && server.calls == 1);
    u32 n = 0;
    CHECK(CALL(proxy, 4, (void *, const u16 *, u32 *), L"Visual", &n) == 1 && n == 6);
    double y = 0;
    CHECK(!CALL(proxy, 5, (void *, double, int, float, double *), 2.5, 4, 0.25f, &y) && y == 10.25);
    // The method's own failure keeps the output that it wrote.
    CHECK(CALL(proxy, 6, (void *, int *), &sum) == 0x80004005u && sum == 5 && server.calls == 4);
    typedef u32(STD *Echo)(void *, Variant, u16 **, Variant *);
    Echo echo = (Echo)proxy->vt[7];
    Variant v = {.type = 8, .text = SysAllocString(L"hello")}, copy = {0};
    u16 *text = SysAllocString(L"abc");
    CHECK(!echo(proxy, v, &text, &copy) && server.calls == 5);
    CHECK(SysStringLen(text) == 18 && text[17] == 'e' && copy.type == 8 && SysStringLen(copy.text) == 6);
    CHECK(SysStringLen(v.text) == 5 && v.text[0] == 'h');
    VariantClear(&v), VariantClear(&copy), SysFreeString(text);
    v = (Variant){.type = 5, .real = 1.5};
    text = SysAllocString(L"abc");
    CHECK(!echo(proxy, v, &text, &copy) && !text && copy.type == 5 && copy.real == 1.5);
    // Interface pointers are refused before anything is sent.
    v = (Variant){.type = 9, .both = {proxy, 0}};
    CHECK(echo(proxy, v, &text, &copy) >> 31 && server.calls == 6 && !copy.type);
    // Lengths beyond the message: the text of the VARIANT claims 1 GiB.
    u32 forged[] = {0x72657355, 0, 5, 0, 8, 0, 8, 0x20000000, 0x40000000, 0x20000000, 0, 0, 0, 0, 0, 0};
    Message bad = {.data = 0x10, .buffer = forged, .bytes = sizeof forged, .method = 7};
    CHECK(CALL(channel.stub, 5, (void *, Message *, void *), &bad, &channel) >> 31 && server.calls == 6);
    channel.broken = 1;
    CHECK(CALL(proxy, 3, (void *, int, int, int *), 1, 1, &sum) == 0x800706bau && !sum);
    channel.broken = 0;
    CHECK(channel.refs == 2 && !channel.buffers);

    // A message that is too short or names no method must not reach the server.
    u32 words[2] = {1, 2};
    Message m = {.data = 0x10, .buffer = words, .bytes = 4, .method = 3};
    CHECK(CALL(channel.stub, 5, (void *, Message *, void *), &m, &channel) >> 31);
    m.bytes = 8, m.method = 8;
    CHECK(CALL(channel.stub, 5, (void *, Message *, void *), &m, &channel) >> 31);
    m.method = 1;
    CHECK(CALL(channel.stub, 5, (void *, Message *, void *), &m, &channel) >> 31);
    CHECK(server.calls == 6 && server.refs == 2);

    CHECK(!QUERY(proxy, unknown, &other) && other == buffer);
    RELEASE(other);
    CALL(buffer, 4, (void *));
    CHECK(channel.refs == 1);
    RELEASE(proxy);
    CHECK(!RELEASE(buffer));
    CALL(channel.stub, 4, (void *));
    CHECK(server.refs == 1 && !RELEASE(channel.stub));
    CHECK(!RELEASE(factory) && !NdrDllCanUnloadNow(factory_space));
    ExitProcess(0);
}
