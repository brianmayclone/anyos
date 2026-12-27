// SPDX-License-Identifier: MIT
// Service proxies of webservices.dll against winhttp_server.py on the host.
// Exit code 0 means success, any other number names the failed check.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define IMPORT __declspec(dllimport)
IMPORT void ExitProcess(U);
typedef struct { U n; const char *p; void *dictionary; U id; } X;
typedef struct { U n; const W *p; } S;
typedef struct { U id; const void *value; U size; } P;
typedef struct { U mapping; const X *local, *ns; U type; const void *d; U offset, options; const void *def; U count; const X *ilocal, *ins; const void *range; } F;
typedef struct { U size, align; const F *const *fields; U count; const X *tl, *tn; const void *parent, *sub; U subs, options; } D;
typedef struct { const X *local, *ns; U type; const void *d; } E;
typedef struct { const X *action; const E *element; } M;
typedef struct { U type; W input, output; } A;
typedef struct { U version; const M *in, *out; U in_options, out_options; W count; const A *parameters; void *stub; U style; } O;
typedef struct { S url; void *headers, *extensions, *identity; } Address;
typedef struct Code { X local, ns; struct Code *sub; } Code;
typedef struct { S text, language; } Reason;
typedef struct { Code *code; Reason *reasons; U count; S actor, node; void *detail; } Fault;
typedef struct { int (*call)(void *, void *, void *, void *); void *state; } Callback;
IMPORT int WsCreateError(const P *, U, void **);
IMPORT int WsResetError(void *);
IMPORT void WsFreeError(void *);
IMPORT int WsGetErrorProperty(void *, U, void *, U);
IMPORT int WsGetErrorString(void *, U, S *);
IMPORT int WsCreateHeap(size_t, size_t, const P *, U, void **, void *);
IMPORT void WsFreeHeap(void *);
IMPORT int WsCreateServiceProxy(U, U, const void *, const P *, U, const P *, U, void **, void *);
IMPORT int WsCreateServiceProxyFromTemplate(U, const P *, U, U, const void *, U, const void *, U, void **, void *);
IMPORT int WsOpenServiceProxy(void *, const Address *, const void *, void *);
IMPORT int WsCloseServiceProxy(void *, const void *, void *);
IMPORT int WsAbortServiceProxy(void *, void *);
IMPORT void WsFreeServiceProxy(void *);
IMPORT int WsCall(void *, const O *, const void **, void *, const P *, U, const void *, void *);
IMPORT int WsGetFaultErrorProperty(void *, U, void *, U);
IMPORT int WsGetFaultErrorDetail(void *, const M *, U, void *, void *, U);
IMPORT int WsAddMappedHeader(void *, const X *, U, U, const void *, U, void *);
IMPORT int WsGetMappedHeader(void *, const X *, U, U, U, U, void *, void *, U, void *);
IMPORT int WsAddCustomHeader(void *, const E *, U, const void *, U, U, void *);

#define CHECK(code, ...) do { if (!(__VA_ARGS__)) ExitProcess(code); } while (0)
#define NAME(text) {sizeof text - 1, text, 0, 0}
#define URL(path) {{sizeof L"http://10.0.2.2:8791" path / 2 - 1, L"http://10.0.2.2:8791" path}, 0, 0, 0}
enum { FAULT = (int)0x803d0013, OPERATION = (int)0x803d0003, ABORTED = (int)0x803d0004, ARG = (int)0x80070057, NOT_FOUND = (int)0x803d000d,
       UNREACHABLE = (int)0x803d0010, U32 = 7, WSZ = 17, STRUCT = 26 };
static const X ns = NAME("urn:echo"), action = NAME("urn:echo/Echo"), echo = NAME("Echo"), response = NAME("EchoResponse"), text = NAME("text"),
               number = NAME("number"), problem = NAME("Problem"), token = NAME("Token"), probe = NAME("X-Probe"), answer = NAME("X-Answer"),
               absent = NAME("X-Absent");
typedef struct { const W *text; U number; } Body;
static const F f_text = {2, &text, &ns, WSZ, 0, offsetof(Body, text), 0, 0, 0, 0, 0, 0},
               f_number = {2, &number, &ns, U32, 0, offsetof(Body, number), 0, 0, 0, 0, 0, 0}, p_number = {2, &number, &ns, U32, 0, 0, 0, 0, 0, 0, 0, 0};
static const F *const body_fields[] = {&f_text, &f_number}, *const problem_fields[] = {&p_number};
static const D body = {sizeof(Body), 8, body_fields, 2, 0, 0, 0, 0, 0, 0}, problem_d = {4, 4, problem_fields, 1, 0, 0, 0, 0, 0, 0};
static const E e_in = {&echo, &ns, STRUCT, &body}, e_out = {&response, &ns, STRUCT, &body}, e_problem = {&problem, &ns, STRUCT, &problem_d},
               e_token = {&token, &ns, WSZ, 0};
static const M m_in = {&action, &e_in}, m_out = {0, &e_out}, m_problem = {0, &e_problem};
// text and number in, text out, number in and out through one variable
static const A parameters[] = {{0, 0, 0xffff}, {0, 1, 1}, {0, 0xffff, 0}};
static const O operation = {1, &m_in, &m_out, 0, 0, 3, parameters, 0, 0};
static void *error, *heap;
static U seen;

static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int before(void *message, void *h, void *state, void *e) {
    const W *value = state, *secret = L"a&b";
    (void)h;
    if (WsAddMappedHeader(message, &probe, WSZ, 2, &(const W *){L"x\r\nEvil: 1"}, sizeof(void *), e) != ARG) return ARG;
    int hr = WsAddMappedHeader(message, &probe, WSZ, 2, &value, sizeof(void *), e);
    return hr ? hr : WsAddCustomHeader(message, &e_token, 2, &secret, sizeof(void *), 0, e);
}
static int after(void *message, void *h, void *state, void *e) {
    void *none = &none;
    int hr = WsGetMappedHeader(message, &answer, 2, 0, U32, 1, h, state, 4, e);
    if (hr) return hr;
    hr = WsGetMappedHeader(message, &absent, 2, 0, WSZ, 3, h, &none, sizeof(void *), e);
    return hr ? hr : none ? ARG : 0;
}
static int call(void *proxy, const W *in, U *count, const W **out, const P *props, U n) {
    void *number_at = count, *text_at = out;
    const void *arguments[] = {&in, &number_at, &text_at};
    return WsCall(proxy, &operation, arguments, heap, props, n, 0, error);
}
static void session(U at, void *proxy, const Address *address, int modern) {
    U count = 41, sub;
    const W *out = 0;
    Fault *fault;
    void *detail = 0;
    static const Callback send = {before, (void *)L"probe"}, receive = {after, &seen};
    const P props[] = {{1, &send, sizeof send}, {2, &receive, sizeof receive}};
    CHECK(at, call(proxy, L"x", &count, &out, 0, 0) == OPERATION);
    CHECK(at + 1, !WsOpenServiceProxy(proxy, address, 0, error));
    CHECK(at + 2, !call(proxy, L"gr\u00fc\u00dfe <&>", &count, &out, 0, 0));
    CHECK(at + 3, count == 42 && same(out, L"gr\u00fc\u00dfe <&>|-|-"));
    seen = 0;
    CHECK(at + 4, !call(proxy, L"again", &count, &out, props, 2));
    CHECK(at + 5, count == 43 && seen == 42 && same(out, L"again|a&b|probe"));
    CHECK(at + 6, !WsResetError(error) && call(proxy, L"fault", &count, &out, 0, 0) == FAULT);
    CHECK(at + 7, !WsGetFaultErrorProperty(error, 0, &fault, sizeof fault) && fault && fault->count == 1 && fault->reasons->text.n == 4);
    CHECK(at + 8, fault->code && fault->code->local.n == 6 && !!fault->code->sub == modern && (!modern || fault->code->sub->ns.n == 5));
    CHECK(at + 9, !WsGetFaultErrorDetail(error, &m_problem, 3, heap, &detail, sizeof(void *)) && detail && *(U *)detail == 7);
    CHECK(at + 10, !WsGetFaultErrorDetail(error, &m_out, 3, heap, &detail, sizeof(void *)) && !detail);
    CHECK(at + 11, !WsGetErrorProperty(error, 0, &sub, 4) && sub);
    // The proxy works after a fault.
    CHECK(at + 12, !WsResetError(error) && !call(proxy, L"", &count, &out, 0, 0) && count == 44 && same(out, L"|-|-"));
    CHECK(at + 13, !WsCloseServiceProxy(proxy, 0, error) && call(proxy, L"x", &count, &out, 0, 0) == OPERATION);
    WsFreeServiceProxy(proxy);
}
void start(void) {
    static const Address old = URL(L"/soap"), modern = URL(L"/soap12"), closed = {{23, L"http://10.0.2.2:8792/xx"}, 0, 0, 0},
                         secure = {{16, L"https://10.0.2.2"}, 0, 0, 0};
    static const U soap11 = 1, transport = 3, utf8 = 5;
    static const P policy[] = {{4, &utf8, 4}, {6, &transport, 4}, {5, &soap11, 4}};
    const struct { const P *list; U count; } channel = {policy, 3};
    void *proxy;
    U count = 1;
    const W *out;
    CHECK(1, !WsCreateError(0, 0, &error) && !WsCreateHeap(1 << 20, 512, 0, 0, &heap, error));
    CHECK(2, !WsCreateServiceProxyFromTemplate(8, 0, 0, 0, 0, 0, &channel, sizeof channel, &proxy, error));
    session(10, proxy, &old, 0);
    CHECK(3, !WsCreateServiceProxy(8, 0, 0, 0, 0, 0, 0, &proxy, error));
    session(30, proxy, &modern, 1);
    CHECK(50, !WsCreateServiceProxy(8, 0, 0, 0, 0, 0, 0, &proxy, error) && WsOpenServiceProxy(proxy, &secure, 0, error) == ARG);
    WsFreeServiceProxy(proxy);
    CHECK(51, !WsCreateServiceProxy(8, 0, 0, 0, 0, 0, 0, &proxy, error) && !WsOpenServiceProxy(proxy, &closed, 0, error));
    CHECK(52, call(proxy, L"x", &count, &out, 0, 0) == UNREACHABLE);
    CHECK(53, !WsAbortServiceProxy(proxy, error) && call(proxy, L"x", &count, &out, 0, 0) == ABORTED);
    WsFreeServiceProxy(proxy);
    WsFreeHeap(heap);
    WsFreeError(error);
    ExitProcess(0);
}
