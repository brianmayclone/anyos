// SPDX-License-Identifier: MIT
// ICalc and ICalcHost: interfaces with proxy and stub tables in the format of MIDL, and an
// object that implements them.
#pragma once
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
API(u32) NdrCStdStubBuffer2_Release(void *, void *);
API(void) NdrStubForwardingFunction(void *, void *, void *, u32 *);
API(int) NdrStubCall2(void *, void *, void *, u32 *);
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
typedef struct { u16 type, more[3]; union { u16 *text; double real; int number; void *both[2]; void *ref; }; } Variant;
typedef struct { Variant *args; int *named; u32 count, names; } Params; // DISPPARAMS
typedef struct Except { u16 code, reserved; u16 *source, *text, *file; u32 help; void *more; u32(STD *fill)(struct Except *); u32 error; } Except;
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
static const u8 host[16] = {0xa0, 0x57, 0x1e, 0x7c, 2, 0, 0x2d, 0x4b, 0x9a, 0x3f, 1, 2, 3, 4, 5, 8};
static const u8 dispatch_id[16] = {0, 4, 2, [8] = 0xc0, [15] = 0x46};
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
// interface ICalcHost : IDispatch { // whose methods belong to another proxy file
//   HRESULT Use([in] ICalc *other, [out] long *sum);
//   HRESULT Make([in] REFIID iid, [out, iid_is(iid)] void **out);
//   HRESULT Swap([in, out] ICalc **calc);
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
    HEAD(7, 4, 3, 0), W(0x0b), S(1), W(28), W(0x2150), S(2), 8, 0, W(0x70), S(3), 8, 0,
    HEAD(8, 4, 3, 0), W(0x10a), S(1), W(46), W(0x13), S(2), W(56), W(0x70), S(3), 8, 0,
    HEAD(9, 3, 2, 0), W(0x1b), S(1), W(68), W(0x70), S(2), 8, 0,
};
enum { P3 = 0, P4 = SIZE + 24, P5 = P4 + SIZE + 18, P6 = P5 + SIZE + 30, P7 = P6 + SIZE + 12,
       H7 = P7 + SIZE + 24, H8 = H7 + SIZE + 18, H9 = H8 + SIZE + 18 };
static const u8 types[] = {0, 0, 0x11, 8, 0x25, 0x5c, 0, 0,
    0xb4, 0x83, W(0), W(sizeof(void *)), W(0), W(0),
    0xb4, 0x83, W(1), W(sizeof(Variant)), W(0), W(0),
    0x2f, 0x5a, 0xa0, 0x57, 0x1e, 0x7c, 2, 0, 0x2d, 0x4b, 0x9a, 0x3f, 1, 2, 3, 4, 5, 6, // 28: ICalc *
    0x15, 3, W(16), 8, 8, 8, 8, 0x5c, 0x5b,                                             // 46: GUID
    0x11, 0x10, W(2), 0x2f, 0x5c, 0x28, 0, S(1), W(1),                                  // 56: iid_is
    0x11, 0x10, W(-42), 0, 0};                                                          // 68: ICalc **
static const struct { const void *size, *marshal, *unmarshal, *release; } users[] = {
    {BSTR_UserSize, BSTR_UserMarshal, BSTR_UserUnmarshal, BSTR_UserFree},
    {VARIANT_UserSize, VARIANT_UserMarshal, VARIANT_UserUnmarshal, VARIANT_UserFree}};
static u16 offsets[8], host_offsets[10];
static void set_offsets(void) {
    offsets[3] = P3, offsets[4] = P4, offsets[5] = P5, offsets[6] = P6, offsets[7] = P7;
    for (int i = 0; i < 7; ++i) host_offsets[i] = 0xffff;
    host_offsets[7] = H7, host_offsets[8] = H8, host_offsets[9] = H9;
}

static void *STD allocate(H n) { return CoTaskMemAlloc(n); }
static void STD release_memory(void *p) { CoTaskMemFree(p); }
static const struct {
    void *spec; void *(STD *allocate)(H); void (STD *release)(void *);
    const void *handle, *rundown, *generic, *expr, *xmit; const u8 *types; int bounds; u32 version;
    void *failure; long midl; const void *faults, *users, *more[6];
} stub_desc = {.allocate = allocate, .release = release_memory, .types = types, .bounds = 1, .version = 0x60001, .users = users};
static const struct { const void *desc; const u8 *procedures; const u16 *offsets; const void *more[3]; }
    proxy_info = {&stub_desc, procedures, offsets, {0}}, host_proxy_info = {&stub_desc, procedures, host_offsets, {0}};
static const struct { const void *desc, *routines; const u8 *procedures; const u16 *offsets; const void *more[4]; }
    server_info = {&stub_desc, 0, procedures, offsets, {0}}, host_info = {&stub_desc, 0, procedures, host_offsets, {0}};
static struct { u32 filler; } factory_space[8];

static u32 STD stub_release(void *stub) { return NdrCStdStubBuffer_Release(stub, factory_space); }
static const struct { const void *info, *iid; H methods[8]; } proxy_table =
    {&proxy_info, calc, {0, 0, 0, (H)-1, (H)-1, (H)-1, (H)-1, (H)-1}};
static const struct { const void *iid, *server; u32 count; const void *dispatch; H methods[10]; } stub_table =
    {calc, &server_info, 8, 0, {[2] = (H)stub_release}};
static u32 STD stub_release2(void *stub) { return NdrCStdStubBuffer2_Release(stub, factory_space); }
static const struct { const void *info, *iid; H methods[10]; } host_proxy =
    {&host_proxy_info, host, {0, 0, 0, 0, 0, 0, 0, (H)-1, (H)-1, (H)-1}};
static const H host_dispatch[] = {0, 0, 0, (H)NdrStubForwardingFunction, (H)NdrStubForwardingFunction,
    (H)NdrStubForwardingFunction, (H)NdrStubForwardingFunction, (H)NdrStubCall2, (H)NdrStubCall2, (H)NdrStubCall2};
static const struct { const void *iid, *server; u32 count; const void *dispatch; H methods[10]; } host_stub =
    {host, &host_info, 10, host_dispatch, {[2] = (H)stub_release2}};
static const void *const proxies[] = {&proxy_table, &host_proxy, 0}, *const stubs[] = {&stub_table, &host_stub, 0};
static const void *const bases[] = {0, dispatch_id, 0};
static const char *const names[] = {"ICalc", "ICalcHost", 0};
static const struct {
    const void *proxies, *stubs, *names, *delegated, *find; u16 count, version; const void *async; H more[3];
} file = {proxies, stubs, names, bases, 0, 2, 2, 0, {0}};
static const void *const files[] = {&file, 0};

typedef struct { const H *vt; int refs, calls; } Server;
static Server hosting;
static u32 STD s_query(Server *s, const void *iid, void **out) {
    *out = 0;
    if (same(iid, host) || same(iid, dispatch_id)) {
        ++s->refs;
        *out = &hosting;
        return 0;
    }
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

// The same object as ICalcHost. It counts references in the one above.
static int (*during_use)(void); // a check that a test makes inside a call
static u32 STD h_query(Server *s, const void *iid, void **out) { (void)s; return s_query(&server, iid, out); }
static u32 STD h_add(Server *s) { (void)s; return s_add(&server); }
static u32 STD h_release(Server *s) { (void)s; return s_release(&server); }
static u32 STD h_count(Server *s, u32 *n) { (void)s; *n = 1; return 0; }
static u32 STD h_info(Server *s, u32 i, u32 lcid, void **out) { (void)s, (void)i, (void)lcid; *out = 0; return 0x80004001u; }
static u32 STD h_names(Server *s, const void *iid, u16 **names, u32 n, u32 lcid, int *ids) {
    (void)s, (void)iid;
    CHECK(lcid == 0x409);
    ids[0] = names[0][0] == 'S' && names[0][3] == 0 ? 5 : -1;
    for (u32 i = 1; i < n; ++i) ids[i] = names[i][0] == 'b' && !names[i][1] ? 1 : -1;
    return ids[0] < 0 || (n > 1 && ids[1] < 0) ? 0x80020006u : 0;
}
static u32 STD h_fill(Except *e) { e->text = SysAllocString(L"late"); return 0; }
static u32 STD h_invoke(Server *s, int id, const void *iid, u32 lcid, u16 flags, Params *a, Variant *result, Except *e, u32 *bad) {
    (void)s, (void)iid, (void)lcid;
    CHECK(flags == 1);
    if (id == 5) { // Sum(a, b, [in, out] long *c, [in, out] BSTR *d, [in, out] VARIANT *e), last argument first
        CHECK(a->count == 5 && a->names == 1 && a->named[0] == 4 && a->args[4].type == 3 && a->args[3].type == 5);
        if (a->args[2].type != 0x4003) { *bad = 2; return 0x80020005u; }
        CHECK(a->args[1].type == 0x4008 && a->args[0].type == 0x400c);
        u16 **text = a->args[1].ref;
        Variant *v = a->args[0].ref;
        CHECK(SysStringLen(*text) == 3 && v->type == 8 && SysStringLen(v->text) == 5);
        *(int *)a->args[2].ref += a->args[4].number + (int)a->args[3].real;
        SysFreeString(*text), *text = SysAllocString(L"longer");
        VariantClear(v), v->type = 3, v->number = 77;
        result->type = 8, result->text = SysAllocString(L"done");
        return 0;
    }
    if (id == 6) { // Fail()
        CHECK(!a->count && !result);
        e->source = SysAllocString(L"calc"), e->error = 0x80040203u, e->fill = h_fill;
        return 0x80020009u;
    }
    CHECK(id == 7 && a->count == 1 && a->args[0].type == 9 && a->args[0].ref && result); // Itself(IDispatch *)
    ADDREF(a->args[0].ref);
    *result = a->args[0];
    return 0;
}
// Every method of IDispatch through a proxy, or on the object itself.
static void check_dispatch(Object *o) {
    static u8 none[16];
    u32 n = 0, bad = 9;
    void *info = &n;
    int ids[2] = {0, 0}, c = 100, first = 4;
    const u16 *names[2] = {L"Sum", L"b"};
    CHECK(!CALL(o, 3, (void *, u32 *), &n) && n == 1);
    CHECK(CALL(o, 4, (void *, u32, u32, void **), 0, 0, &info) == 0x80004001u && !info);
#define IDS(count) CALL(o, 5, (void *, void *, const u16 **, u32, u32, int *), none, names, count, 0x409, ids)
    CHECK(!IDS(2) && ids[0] == 5 && ids[1] == 1);
    names[1] = L"unknown";
    CHECK(IDS(2) == 0x80020006u && ids[0] == 5 && ids[1] == -1);
#define INVOKE(id, params, result, except, bad)                                                                        \
    CALL(o, 6, (void *, int, void *, u32, u16, Params *, Variant *, Except *, u32 *), id, none, 0x409, 1, params, result, except, bad)
    u16 *text = SysAllocString(L"abc");
    Variant inner = {.type = 8, .text = SysAllocString(L"hello")}, result = {0};
    Variant args[5] = {{.type = 0x400c, .ref = &inner}, {.type = 0x4008, .ref = &text}, {.type = 0x4003, .ref = &c},
                       {.type = 5, .real = 20}, {.type = 3, .number = 3}};
    Params params = {args, &first, 5, 1}, empty = {0, 0, 0, 0};
    CHECK(!INVOKE(5, &params, &result, 0, 0) && c == 123 && result.type == 8 && SysStringLen(result.text) == 4);
    CHECK(SysStringLen(text) == 6 && inner.type == 3 && inner.number == 77);
    VariantClear(&result), SysFreeString(text);
    args[2] = (Variant){.type = 3};
    text = 0;
    CHECK(INVOKE(5, &params, &result, 0, &bad) == 0x80020005u && bad == 2);
    Except e = {0};
    CHECK(INVOKE(6, &empty, 0, &e, 0) == 0x80020009u && e.error == 0x80040203u && SysStringLen(e.source) == 4);
    if (e.fill) e.fill(&e);
    CHECK(SysStringLen(e.text) == 4 && !e.file);
    SysFreeString(e.source), SysFreeString(e.text);
    args[0] = (Variant){.type = 9, .ref = o};
    params = (Params){args, 0, 1, 0};
    CHECK(!INVOKE(7, &params, &result, 0, 0) && result.type == 9 && result.ref);
    void *a = 0, *b = 0;
    CHECK(!QUERY(result.ref, unknown, &a) && !QUERY(o, unknown, &b) && a == b);
    RELEASE(a), RELEASE(b), VariantClear(&result);
}
static u32 STD h_use(Server *s, Object *other, int *sum) {
    ++s->calls;
    u32 level = during_use ? (u32)during_use() : 1;
    CHECK(level);
    return other ? CALL(other, 3, (void *, int, int, int *), 20, 3, sum) : level;
}
static u32 STD h_make(Server *s, const void *iid, void **out) { ++s->calls; return s_query(&server, iid, out); }
static const void *calc_iid(void) { return calc; }
static u32 STD h_swap(Server *s, Object **calc) {
    ++s->calls;
    if (*calc) {
        RELEASE(*calc);
        *calc = 0;
        return 0;
    }
    return s_query(&server, calc_iid(), (void **)calc);
}
static const H host_methods[] = {(H)h_query, (H)h_add, (H)h_release, (H)h_count, (H)h_info, (H)h_names, (H)h_invoke,
                                 (H)h_use, (H)h_make, (H)h_swap};
static Server hosting = {host_methods, 1, 0};
