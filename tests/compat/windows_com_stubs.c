// SPDX-License-Identifier: MIT
// A COM proxy and its stub from tables in MIDL's format, joined by a channel
// of the test itself. Exit 0, or the line that failed.
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef __UINTPTR_TYPE__ H;
#define NULL ((void *)0)
#define STD __stdcall
#define API(type) __declspec(dllimport) type STD
int _fltused;
API(void) ExitProcess(u32);
API(void *) CoTaskMemAlloc(H);
API(void) CoTaskMemFree(void *);
API(u32) NdrDllGetClassObject(const void *, const void *, void **, const void *, const void *, void *);
API(u32) NdrDllCanUnloadNow(void *);
API(u32) NdrCStdStubBuffer_Release(void *, void *);
API(u16 *) SysAllocString(const u16 *);
API(void) SysFreeString(u16 *);
API(u32) SysStringLen(const u16 *);
API(u32) VariantClear(void *);
API(u32) BSTR_UserSize(u32 *, u32, void *);
API(u8 *) BSTR_UserMarshal(u32 *, u8 *, void *);
API(u8 *) BSTR_UserUnmarshal(u32 *, u8 *, void *);
API(void) BSTR_UserFree(u32 *, void *);
API(u32) VARIANT_UserSize(u32 *, u32, void *);
API(u8 *) VARIANT_UserMarshal(u32 *, u8 *, void *);
API(u8 *) VARIANT_UserUnmarshal(u32 *, u8 *, void *);
API(void) VARIANT_UserFree(u32 *, void *);
typedef struct { u16 type, more[3]; union { u16 *text; double real; int number; void *both[2]; }; } Variant;
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

typedef struct {
    H handle; u32 data; void *buffer; u32 bytes, method; void *reserved[5]; u32 flags;
} Message;
typedef struct { const H *vt; } Object;
#define CALL(o, n, types, ...) ((u32(STD *) types)((Object *)(o))->vt[n])(o, ##__VA_ARGS__)
#define QUERY(o, iid, out) CALL(o, 0, (void *, const void *, void **), iid, (void **)(out))
#define ADDREF(o) CALL(o, 1, (void *))
#define RELEASE(o) CALL(o, 2, (void *))

static const u8 unknown[16] = {[8] = 0xc0, [15] = 0x46};
static const u8 psfactory[16] = {0xd0, 0x69, 0xf5, 0xd5, 0x3b, 0x59, 0x1a, 0x10, 0xb5, 0x69, 8, 0, 0x2b, 0x2d, 0xbf, 0x7a};
static const u8 calc[16] = {0xa0, 0x57, 0x1e, 0x7c, 2, 0, 0x2d, 0x4b, 0x9a, 0x3f, 1, 2, 3, 4, 5, 6};
static const u8 class[16] = {0xa0, 0x57, 0x1e, 0x7c, 2, 0, 0x2d, 0x4b, 0x9a, 0x3f, 1, 2, 3, 4, 5, 7};
static int same(const void *a, const void *b) {
    for (int i = 0; i < 16; ++i) if (((const u8 *)a)[i] != ((const u8 *)b)[i]) return 0;
    return 1;
}

// interface ICalc : IUnknown {
//   HRESULT Add([in] long a, [in] long b, [out] long *sum);
//   HRESULT Length([in, string] const wchar_t *text, [out] unsigned long *n);
//   HRESULT Scale([in] double x, [in] long by, [in] float plus, [out] double *y);
//   HRESULT Fail([out] long *value);
//   HRESULT Echo([in] VARIANT v, [in, out] BSTR *text, [out] VARIANT *copy);
// };
#define W(x) (u8)(x), (u8)((x) >> 8)
#define S(slot) W((slot) * sizeof(H))
#ifdef _WIN64
#define EXT(mask) 10, 1, 0, 0, 0, 0, 0, 0, W(mask)
#define D 1
#define V 1 // a VARIANT goes by address
#define BY_VALUE 0x10b
#else
#define EXT(mask) 8, 1, 0, 0, 0, 0, 0, 0
#define D 2
#define V 4
#define BY_VALUE 0x8b
#endif
#define HEAD(n, words, count, mask) 0x33, 0x6c, 0, 0, 0, 0, W(n), S(words), W(16), W(36), 0x44, count, EXT(mask)
#define SIZE (16 + (sizeof(H) == 8 ? 10 : 8))
static const u8 procedures[] = {
    HEAD(3, 5, 4, 0), W(0x48), S(1), 8, 0, W(0x48), S(2), 8, 0, W(0x2150), S(3), 8, 0, W(0x70), S(4), 8, 0,
    HEAD(4, 4, 3, 0), W(0x10b), S(1), W(4), W(0x2150), S(2), 8, 0, W(0x70), S(3), 8, 0,
    HEAD(5, 5 + D, 5, 0x82), W(0x48), S(1), 12, 0, W(0x48), S(1 + D), 8, 0, W(0x48), S(2 + D), 10, 0,
        W(0x2150), S(3 + D), 12, 0, W(0x70), S(4 + D), 8, 0,
    HEAD(6, 3, 2, 0), W(0x2150), S(1), 8, 0, W(0x70), S(2), 8, 0,
    HEAD(7, 4 + V, 4, 0), W(BY_VALUE), S(1), W(18), W(0x11b), S(1 + V), W(8), W(0x4113), S(2 + V), W(18),
        W(0x70), S(3 + V), 8, 0,
};
enum { P3 = 0, P4 = SIZE + 24, P5 = P4 + SIZE + 18, P6 = P5 + SIZE + 30, P7 = P6 + SIZE + 12 };
static const u8 types[] = {0, 0, 0x11, 8, 0x25, 0x5c, 0, 0,
    0xb4, 0x83, W(0), W(sizeof(void *)), W(0), W(0),
    0xb4, 0x83, W(1), W(sizeof(Variant)), W(0), W(0), 0, 0};
static const struct { const void *size, *marshal, *unmarshal, *release; } users[] = {
    {BSTR_UserSize, BSTR_UserMarshal, BSTR_UserUnmarshal, BSTR_UserFree},
    {VARIANT_UserSize, VARIANT_UserMarshal, VARIANT_UserUnmarshal, VARIANT_UserFree}};
static u16 offsets[8];

static void *STD allocate(H n) { return CoTaskMemAlloc(n); }
static void STD release_memory(void *p) { CoTaskMemFree(p); }
static const struct {
    void *spec; void *(STD *allocate)(H); void (STD *release)(void *);
    const void *handle, *rundown, *generic, *expr, *xmit; const u8 *types; int bounds; u32 version;
    void *failure; long midl; const void *faults, *users, *more[6];
} stub_desc = {.allocate = allocate, .release = release_memory, .types = types, .bounds = 1, .version = 0x60001, .users = users};
static const struct { const void *desc; const u8 *procedures; const u16 *offsets; const void *more[3]; }
    proxy_info = {&stub_desc, procedures, offsets, {0}};
static const struct { const void *desc, *routines; const u8 *procedures; const u16 *offsets; const void *more[4]; }
    server_info = {&stub_desc, 0, procedures, offsets, {0}};
static struct { u32 filler; } factory_space[8];

static u32 STD stub_release(void *stub) { return NdrCStdStubBuffer_Release(stub, factory_space); }
static const struct { const void *info, *iid; H methods[8]; } proxy_table =
    {&proxy_info, calc, {0, 0, 0, (H)-1, (H)-1, (H)-1, (H)-1, (H)-1}};
static const struct { const void *iid, *server; u32 count; const void *dispatch; H methods[10]; } stub_table =
    {calc, &server_info, 8, 0, {[2] = (H)stub_release}};
static const void *const proxies[] = {&proxy_table, 0}, *const stubs[] = {&stub_table, 0};
static const char *const names[] = {"ICalc", 0};
static const struct {
    const void *proxies, *stubs, *names, *delegated, *find; u16 count, version; const void *async; H more[3];
} file = {proxies, stubs, names, 0, 0, 1, 2, 0, {0}};
static const void *const files[] = {&file, 0};

typedef struct { const H *vt; int refs, calls; } Server;
static u32 STD s_query(Server *s, const void *iid, void **out) {
    *out = 0;
    if (!same(iid, unknown) && !same(iid, calc)) return 0x80004002u;
    ++s->refs;
    *out = s;
    return 0;
}
static u32 STD s_add(Server *s) { return (u32)++s->refs; }
static u32 STD s_release(Server *s) { return (u32)--s->refs; }
static u32 STD s_sum(Server *s, int a, int b, int *sum) { ++s->calls; *sum = a + b; return 0; }
static u32 STD s_length(Server *s, const u16 *text, u32 *n) {
    ++s->calls;
    for (*n = 0; text[*n]; ++*n) {}
    return 1; // S_FALSE has to arrive as it is
}
static u32 STD s_scale(Server *s, double x, int by, float plus, double *y) {
    ++s->calls;
    *y = x * by + plus;
    return 0;
}
static u32 STD s_fail(Server *s, int *value) { ++s->calls; *value = 5; return 0x80004005u; }
static u32 STD s_echo(Server *s, Variant v, u16 **text, Variant *copy) {
    ++s->calls;
    if (v.type == 9) return 0;
    CHECK(copy->type == 0 && SysStringLen(*text) == 3 && (*text)[2] == 'c');
    *copy = v;
    if (v.type == 8) {
        CHECK(SysStringLen(v.text) == 5 && v.text[4] == 'o');
        copy->text = SysAllocString(L"answer");
    }
    SysFreeString(*text);
    *text = v.type == 8 ? SysAllocString(L"longer than before") : 0;
    return 0;
}
static const H server_methods[] = {(H)s_query, (H)s_add, (H)s_release, (H)s_sum, (H)s_length, (H)s_scale, (H)s_fail, (H)s_echo};
static Server server = {server_methods, 1, 0};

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
    offsets[3] = P3, offsets[4] = P4, offsets[5] = P5, offsets[6] = P6, offsets[7] = P7;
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
