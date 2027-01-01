// SPDX-License-Identifier: MIT
// Local RPC only. Endpoint ownership and access checks live in the anyOS
// kernel. No socket, ambient credentials or foreign pointers are involved.
#include "rpc.h"
#include "dispatcher.h"
#include "news.h"
typedef uintptr_t Handle;
typedef u32 (__stdcall *ThreadProc)(void *);
DISPATCH_IMPORT Handle __stdcall CreateThread(const u32 *, uintptr_t, ThreadProc, void *, u32, u32 *);
DISPATCH_IMPORT u32 __stdcall GetCurrentThreadId(void);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int,
                                                 const char *, int *);
DISPATCH_IMPORT u32 __stdcall CoCreateGuid(void *);
int __stdcall StringFromGUID2(const uint8_t *, u16 *, int);
enum { RUN_AS_PROCESS = 3 }; // kernel/src/syscall/windows/restrict.rs
#ifdef _M_IX86
extern void *malloc(size_t);
extern void free(void *);
void *wxe_rpc_alloc(u32 n) { return malloc(n); }
void wxe_rpc_free(void *p) { free(p); }
static u32 WxeLocalUserName(char *out, u32 cap) { return wxe_call(0x2ab, U(out), cap, 0, 0); }
static u32 WxeCurrentPrincipal(u32 *out) { return wxe_call(0x2aa, U(out), 0, 0, 0); }
static u32 WxeRpc(u32 op, Handle a, Handle b, Handle c) { return wxe_call(0x2c1, op, a, b, c); }
static void run_as_process(void) { wxe_call(0x31d, RUN_AS_PROCESS, 0, 0, 0); }
#else
DISPATCH_IMPORT Handle GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(Handle, u32, size_t);
DISPATCH_IMPORT int HeapFree(Handle, u32, void *);
DISPATCH_IMPORT u32 WxeCurrentPrincipal(u32 *);
DISPATCH_IMPORT u32 WxeLocalUserName(char *, u32);
DISPATCH_IMPORT u32 WxeRpc(u32, Handle, Handle, Handle);
DISPATCH_IMPORT uint64_t WxeRestrict(u32, Handle, uint64_t);
static void run_as_process(void) { WxeRestrict(RUN_AS_PROCESS, 0, 0); }
void *wxe_rpc_alloc(u32 n) { return HeapAlloc(GetProcessHeap(), 0, n); }
void wxe_rpc_free(void *p) { if (p) HeapFree(GetProcessHeap(), 0, p); }
#endif

enum {
    DENIED = 5, NOMEM = 14, INVALID = 87, PENDING = 997,
    INVALID_STRING = 1700, BAD_HANDLE = 1702, BAD_PROTOCOL = 1703, INVALID_UUID = 1705, BAD_ENDPOINT = 1706,
    BAD_ADDRESS = 1707, ALREADY_REGISTERED = 1711, LISTENING = 1713, NOT_LISTENING = 1715,
    NO_INTERFACE = 1717, NO_ENDPOINT = 1719, BUSY = 1723, FAILED = 1726, BAD_SYNTAX = 1730,
    BAD_AUTH = 1747, UNSUPPORTED = 1764, BAD_STUB_DATA = 1783,
    RESERVE = 1, LISTEN = 2, PROBE = 3, SEND = 4, RECEIVE = 5, REPLY = 6, CANCEL = 7,
    SET_INTERFACE = 8, CHECK_INTERFACE = 9, IMPERSONATE = 13,
    NEGOTIATE = 9, WINNT = 10, GSS_KERBEROS = 16, PRIVACY = 6,
    MAX_NAME = 128, MAX_BINDINGS = 64, MAX_INTERFACES = 32, MAX_WORKERS = 4, CALL_TIMEOUT = 12
};
typedef struct {
    WxeRpcSyntax iid;
    u32 proc, service, level, size, status, id, principal;
} WxePacket;
_Static_assert(sizeof(WxePacket) == 48, "WXE local RPC packet ABI");

typedef struct {
    Handle id;
    u16 name[MAX_NAME + 1];
    u32 service, timeout;
} Binding;
typedef u32 (__stdcall *Check)(void *, Handle);
#ifdef _M_IX86
u32 wxe_rpc_dispatch(RPC_DISPATCH_FUNCTION, RPC_MESSAGE *, Check);
#endif
typedef struct {
    RPC_SERVER_INTERFACE *spec;
    void *epv;
    Check check;
    u32 flags, limit, active, restricted;
} Interface;
static Binding bindings[MAX_BINDINGS];
static Interface interfaces[MAX_INTERFACES];
static u32 lock, generation, listening, running, registered_services;

static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }
static int local(const u16 *s) {
    static const char name[] = "ncalrpc";
    if (!s)
        return 0;
    for (unsigned i = 0; i < 7; ++i)
        if ((s[i] | 32u) != (unsigned)name[i])
            return 0;
    return 1;
}
static u32 length(const u16 *ep, int bracket) {
    if (!ep)
        return 0;
    for (u32 i = 0; i <= MAX_NAME; ++i) {
        u16 c = ep[i];
        if (!c || c == ']')
            return (bracket ? c == ']' && !ep[i + 1] : !c) ? i : 0;
        if (c < 32 || c == '[' || c == ',' || c == '/' || c == '\\')
            return 0;
    }
    return 0;
}
static u32 compose(const u16 *ep, u16 **out) {
    u32 n = length(ep, 0);
    if (!n)
        return BAD_ENDPOINT;
    u16 *s = wxe_rpc_alloc((n + 11) * 2);
    if (!s)
        return NOMEM;
    __builtin_memcpy(s, L"ncalrpc:[", 18);
    __builtin_memcpy(s + 9, ep, n * 2);
    s[n + 9] = ']';
    s[n + 10] = 0;
    *out = s;
    return 0;
}
#ifndef _M_IX86
#include "uuid_sequence64.h"
#endif
u32 WIN(UuidCreate, 4) UuidCreate(void *out) {
    if (!out)
        return INVALID;
    return CoCreateGuid(out) ? 1739 : 0;
}
// The local COM parser checks all hex digits and separators and applies
// GUID field byte order. RPC accepts only the unbraced canonical form.
typedef struct { uint8_t bytes[16]; } RpcGuid;
u32 __stdcall IIDFromString(const u16 *, RpcGuid *);
static u32 parse_rpc_uuid(const uint8_t *ansi, const u16 *wide, void *out) {
    if (!out)
        return INVALID;
    RpcGuid guid = {{0}};
    if (ansi || wide) {
        u16 text[39];
        text[0] = '{';
        for (u32 i = 0; i < 36; ++i) {
            u16 c = ansi ? ansi[i] : wide[i];
            if (!c)
                return INVALID_UUID;
            text[i + 1] = c;
        }
        if (ansi ? ansi[36] : wide[36])
            return INVALID_UUID;
        text[37] = '}';
        text[38] = 0;
        if (IIDFromString(text, &guid))
            return INVALID_UUID;
    }
    __builtin_memcpy(out, guid.bytes, sizeof(guid.bytes));
    return 0;
}
u32 WIN(UuidFromStringA, 8) UuidFromStringA(const uint8_t *text, void *out) {
    return parse_rpc_uuid(text, NULL, out);
}
u32 WIN(UuidFromStringW, 8) UuidFromStringW(const u16 *text, void *out) {
    return parse_rpc_uuid(NULL, text, out);
}
u32 WIN(UuidToStringW, 8) UuidToStringW(const uint8_t *uuid, u16 **out) {
    static const uint8_t nil[16];
    if (!out)
        return INVALID;
    *out = wxe_rpc_alloc(74);
    if (!*out)
        return NOMEM;
    u16 text[39];
    StringFromGUID2(uuid ? uuid : nil, text, 39);
    for (u32 i = 0; i < 36; ++i) {
        u16 c = text[i + 1];
        (*out)[i] = c >= 'A' && c <= 'F' ? c + 32 : c;
    }
    (*out)[36] = 0;
    return 0;
}
u32 WIN(UuidToStringA, 8) UuidToStringA(const uint8_t *uuid, char **out) {
    u16 *wide;
    u32 error = out ? UuidToStringW(uuid, &wide) : INVALID;
    if (error) return error;
    if ((*out = wxe_rpc_alloc(37)))
        for (u32 i = 0; i < 37; ++i) (*out)[i] = (char)wide[i];
    wxe_rpc_free(wide);
    return *out ? 0 : NOMEM;
}
// The NTSTATUS for an error of the RPC runtime; others stay as they are.
int WIN(I_RpcMapWin32Status, 4) I_RpcMapWin32Status(u32 error) {
    static const u32 map[][2] = {
        {5, 0xc0000022}, {6, 0xc0000008}, {8, 0xc0000017}, {14, 0xc0000017}, {87, 0xc000000d}, {122, 0xc0000023},
        {998, 0xc0000005}, {1702, 0xc0020003}, {1703, 0xc0020004}, {1704, 0xc0020005}, {1705, 0xc0020006},
        {1706, 0xc0020007}, {1707, 0xc0020008}, {1717, 0xc0020012}, {1722, 0xc0020017}, {1723, 0xc0020018},
        {1726, 0xc002001b}, {1727, 0xc002001c}, {1728, 0xc002001d}, {1734, 0xc0020023}, {1753, 0xc0020034}};
    for (u32 i = 0; i < sizeof map / sizeof *map; ++i)
        if (map[i][0] == error) return (int)map[i][1];
    return (int)error;
}
u32 WIN(RpcStringFreeW, 4) RpcStringFreeW(u16 **text) {
    if (!text)
        return INVALID;
    wxe_rpc_free(*text);
    *text = NULL;
    return 0;
}
u32 WIN(RpcStringFreeA, 4) RpcStringFreeA(char **text) {
    if (!text)
        return INVALID;
    wxe_rpc_free(*text);
    *text = NULL;
    return 0;
}
static int local_ansi(const char *protseq) {
    u16 protocol[8];
    return protseq && MultiByteToWideChar(0, 0, protseq, -1, protocol, 8) == 8 && local(protocol);
}
u32 WIN(RpcStringBindingComposeW, 24)
    RpcStringBindingComposeW(const u16 *object, const u16 *protseq, const u16 *network,
                             const u16 *ep, const u16 *options, u16 **out) {
    if (!out)
        return INVALID;
    *out = NULL;
    if (!local(protseq) || protseq[7])
        return BAD_PROTOCOL;
    if (network && *network)
        return BAD_ADDRESS;
    if ((object && *object) || (options && *options))
        return UNSUPPORTED;
    return compose(ep, out);
}
u32 WIN(RpcStringBindingComposeA, 24)
    RpcStringBindingComposeA(const char *object, const char *protseq, const char *network,
                             const char *ep, const char *options, char **out) {
    if (!out)
        return INVALID;
    *out = NULL;
    if (!local_ansi(protseq))
        return BAD_PROTOCOL;
    if (network && *network)
        return BAD_ADDRESS;
    if ((object && *object) || (options && *options))
        return UNSUPPORTED;
    u16 endpoint[MAX_NAME + 1], *wide;
    if (!ep || !MultiByteToWideChar(0, 0, ep, -1, endpoint, MAX_NAME + 1))
        return BAD_ENDPOINT;
    u32 status = compose(endpoint, &wide);
    if (status)
        return status;
    int n = WideCharToMultiByte(0, 0, wide, -1, NULL, 0, NULL, NULL);
    if (!n)
        status = BAD_ENDPOINT;
    else if (!(*out = wxe_rpc_alloc(n)))
        status = NOMEM;
    else if (!WideCharToMultiByte(0, 0, wide, -1, *out, n, NULL, NULL)) {
        RpcStringFreeA(out);
        status = BAD_ENDPOINT;
    }
    RpcStringFreeW(&wide);
    return status;
}
static Binding *lookup(Handle id) {
    Binding *b = bindings + id % MAX_BINDINGS;
    return id && b->id == id ? b : NULL;
}
static int snapshot(Handle id, Binding *out) {
    enter();
    Binding *b = lookup(id);
    if (b)
        *out = *b;
    leave();
    return b != NULL;
}
static u32 add_binding(const Binding *from, Handle *out) {
    enter();
    for (u32 i = 0; i < MAX_BINDINGS; ++i) {
        Handle id = 0x56000000u | ((++generation) & 0x00ffffff);
        Binding *b = bindings + id % MAX_BINDINGS;
        if (b->id)
            continue;
        *b = *from;
        b->id = *out = id;
        leave();
        return 0;
    }
    leave();
    return NOMEM;
}
u32 WIN(RpcBindingFromStringBindingW, 8) RpcBindingFromStringBindingW(const u16 *text, Handle *out) {
    if (!out)
        return INVALID;
    *out = 0;
    if (!local(text) || text[7] != ':' || text[8] != '[')
        return INVALID_STRING;
    u32 n = length(text + 9, 1);
    if (!n)
        return BAD_ENDPOINT;
    Binding b = {0};
    __builtin_memcpy(b.name, text + 9, n * 2);
    return add_binding(&b, out);
}
// Binding owns its endpoint inline. The new slot keeps the authentication
// service and timeout even if the caller changes or frees the original.
u32 WIN(RpcBindingCopy, 8) RpcBindingCopy(Handle id, Handle *out) {
    if (!out)
        return INVALID;
    *out = 0;
    Binding b;
    return snapshot(id, &b) ? add_binding(&b, out) : BAD_HANDLE;
}
u32 WIN(RpcBindingFromStringBindingA, 8) RpcBindingFromStringBindingA(const char *text, Handle *out) {
    if (!out)
        return INVALID;
    *out = 0;
    u16 wide[MAX_NAME + 11];
    if (!text || !MultiByteToWideChar(0, 0, text, -1, wide, MAX_NAME + 11))
        return INVALID_STRING;
    return RpcBindingFromStringBindingW(wide, out);
}
u32 WIN(RpcBindingToStringBindingW, 8) RpcBindingToStringBindingW(Handle id, u16 **out) {
    if (!out)
        return INVALID;
    *out = NULL;
    Binding b;
    return snapshot(id, &b) ? compose(b.name, out) : BAD_HANDLE;
}
u32 WIN(RpcBindingFree, 4) RpcBindingFree(Handle *id) {
    if (!id)
        return INVALID;
    enter();
    Binding *b = lookup(*id);
    if (b)
        b->id = *id = 0;
    leave();
    return b ? 0 : BAD_HANDLE;
}
u32 WIN(RpcBindingSetOption, 12) RpcBindingSetOption(Handle id, u32 option, Handle value) {
    if (option != CALL_TIMEOUT)
        return UNSUPPORTED;
    if (value > UINT32_MAX && value != UINTPTR_MAX)
        return 1709; // RPC_S_INVALID_TIMEOUT
    enter();
    Binding *b = lookup(id);
    if (b)
        b->timeout = (u32)value;
    leave();
    return b ? 0 : BAD_HANDLE;
}
u32 WIN(RpcBindingInqOption, 12) RpcBindingInqOption(Handle id, u32 option, Handle *out) {
    if (!out)
        return INVALID;
    if (option != CALL_TIMEOUT)
        return UNSUPPORTED;
    Binding b;
    if (!snapshot(id, &b))
        return BAD_HANDLE;
    *out = b.timeout;
    return 0;
}
// The kernel only connects endpoints and clients of the same anyOS user.
// A named server is therefore either that user's own account, or SYSTEM if
// the user runs the WXE services. Any other name can never be reached.
int __stdcall LookupAccountSidW(const u16 *, const void *, u16 *, u32 *, u16 *, u32 *, u32 *);
static u16 fold(u16 c) { return c >= 'a' && c <= 'z' ? c - 32 : c; }
static const u16 *skip(const u16 *text, const u16 *part) {
    while (*part && fold(*text) == fold(*part))
        ++text, ++part;
    return *part ? NULL : text;
}
// Whether `principal` names an account whose servers this caller can reach: its
// own one, or the system account with the services of the machine.
static int local_server(const u16 *principal) {
    u32 identity;
    if (!WxeCurrentPrincipal(&identity))
        return 0;
    const u32 ids[2][4] = {{0x201, 22u << 24, 1, identity & 65535}, {0x101, 5u << 24, 18, 0}};
    for (unsigned i = 0; i < 2; ++i) {
        u16 name[257], domain[257];
        u32 n = 257, m = 257, use;
        if (!LookupAccountSidW(NULL, ids[i], name, &n, domain, &m, &use))
            continue;
        const u16 *rest = skip(principal, domain);
        if (!rest || *rest++ != '\\')
            rest = principal;
        rest = skip(rest, name);
        if (rest && !*rest)
            return 1;
    }
    return 0;
}

typedef struct {
    u32 version, capabilities, tracking, impersonation;
} SecurityQos;
u32 WIN(RpcBindingSetAuthInfoExW, 28)
    RpcBindingSetAuthInfoExW(Handle id, const u16 *principal, u32 level, u32 service, void *identity, u32 authz,
                             const SecurityQos *qos) {
    // ncalrpc always uses transport security. Foreign credentials would
    // require a separate security provider.
    if (identity)
        return UNSUPPORTED;
    if (qos && (!qos->version || qos->version > 5 || qos->tracking > 1 || qos->impersonation > 4))
        return INVALID;
    // ncalrpc has only the local transport provider. Negotiate can
    // select it for the signed-in user, never a named domain principal.
    if (service == UINT32_MAX || service == NEGOTIATE)
        service = WINNT;
    if (service && service != WINNT)
        return BAD_AUTH;
    // WINNT has no authorization service and ignores this parameter.
    if (authz && service != WINNT)
        return UNSUPPORTED;
    if (level > PRIVACY)
        return 1748;
    if (principal && *principal && !local_server(principal))
        return UNSUPPORTED;
    enter();
    Binding *b = lookup(id);
    if (b)
        b->service = service;
    leave();
    return b ? 0 : BAD_HANDLE;
}
u32 WIN(RpcBindingSetAuthInfoW, 24)
    RpcBindingSetAuthInfoW(Handle id, const u16 *principal, u32 level, u32 service, void *identity, u32 authz) {
    return RpcBindingSetAuthInfoExW(id, principal, level, service, identity, authz, NULL);
}
u32 WIN(RpcMgmtIsServerListening, 4) RpcMgmtIsServerListening(Handle id) {
    Binding b;
    if (id && !snapshot(id, &b))
        return BAD_HANDLE;
    return WxeRpc(PROBE, id ? (Handle)b.name : 0, 0, 0);
}

u32 wxe_rpc_call(Handle id, const WxeRpcSyntax *iid, u32 proc, const void *input, u32 input_size,
                 void **output, u32 *output_size) {
    if (!iid || !output || !output_size || input_size > WXE_RPC_MAX_BYTES || (!input && input_size))
        return INVALID;
    *output = NULL;
    *output_size = 0;
    Binding b;
    if (!snapshot(id, &b))
        return BAD_HANDLE;
    void *buffer = wxe_rpc_alloc(WXE_RPC_MAX_BYTES);
    if (!buffer)
        return NOMEM;
    WxePacket p = {*iid, proc, b.service, PRIVACY, input_size, 0, 0, 0};
    u32 error = WxeRpc(SEND, (Handle)b.name, (Handle)&p, (Handle)input);
    if (!error) {
        u32 start = GetTickCount();
        for (;;) {
            u32 seen = news_number();
            error = WxeRpc(RECEIVE, p.id, (Handle)&p, (Handle)buffer);
            if (error != PENDING)
                break;
            // RPC_C_OPT_CALL_TIMEOUT uses milliseconds. Both zero and
            // INFINITE leave completion to the server or transport teardown.
            if (b.timeout && b.timeout != UINT32_MAX &&
                (u32)(GetTickCount() - start) >= b.timeout) {
                WxeRpc(CANCEL, p.id, 0, 0);
                error = 1818; // RPC_S_CALL_CANCELLED
                break;
            }
            news_answer(seen, start, b.timeout ? b.timeout : UINT32_MAX);
        }
    }
    if (error || p.status) {
        wxe_rpc_free(buffer);
        return error ? error : p.status;
    }
    *output = buffer;
    *output_size = p.size;
    return 0;
}

// Threads that wait until calls or the whole listener have ended.
static u32 watchers[8];
static u32 *watch(void) {
    for (unsigned i = 0; i < sizeof watchers / sizeof *watchers; ++i) {
        u32 none = 0;
        if (__atomic_compare_exchange_n(&watchers[i], &none, GetCurrentThreadId(), 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST))
            return &watchers[i];
    }
    return NULL; // All places are taken. This thread looks more often.
}
static void unwatch(u32 *place) {
    if (place) __atomic_store_n(place, 0, __ATOMIC_SEQ_CST);
}
static void tell_watchers(void) {
    for (unsigned i = 0; i < sizeof watchers / sizeof *watchers; ++i) {
        u32 tid = __atomic_load_n(&watchers[i], __ATOMIC_SEQ_CST);
        if (tid) news_tell(tid);
    }
}

typedef struct {
    RPC_MESSAGE *message;
    void *input, *result;
    u32 capacity, fault, thread, service, principal;
    u32 id;
    int impersonating; // 1: it is our own user, FOREIGN: the kernel runs us as the caller
    u16 name[257];
} Call;
// NAMED: a service of an installation knows that root called. It does not get those
// rights. If the caller is a sandbox of root, it has not even its own until it reverts.
enum { FOREIGN = 2, NAMED = 3 };
// A handler may synchronously enter a second local endpoint. Each worker
// owns its reply and impersonation state for the lifetime of the dispatch.
static Call workers[MAX_WORKERS];
static Call *active_binding(Handle binding) {
    u32 tid = GetCurrentThreadId();
    for (unsigned i = 0; i < MAX_WORKERS; ++i) {
        Call *call = &workers[i];
        if (tid && __atomic_load_n(&call->thread, __ATOMIC_ACQUIRE) == tid)
            return call->message && (!binding || call->message->Handle == binding) ? call : NULL;
    }
    return NULL;
}
// Keep client buffers separate from the listener's input and reply. Only
// allocations belonging to this message may be freed or sent.
typedef struct {
    RPC_MESSAGE *owner;
    void *data;
    u32 capacity;
} ClientBuffer;
static ClientBuffer clients[MAX_BINDINGS];

static ClientBuffer *client_slot(RPC_MESSAGE *m) {
    for (unsigned i = 0; i < MAX_BINDINGS; ++i)
        if (clients[i].owner == m)
            return &clients[i];
    return NULL;
}

static u32 allocate_client(RPC_MESSAGE *m) {
    if (!m || m->BufferLength > WXE_RPC_MAX_BYTES)
        return INVALID;
    enter();
    ClientBuffer *s = client_slot(NULL);
    u32 error = 0;
    if (!lookup(m->Handle))
        error = BAD_HANDLE;
    else if (!s)
        error = BUSY;
    else if (client_slot(m))
        error = INVALID;
    else {
        u32 length = m->BufferLength;
        void *p = wxe_rpc_alloc(length ? length : 1);
        if (!p)
            error = NOMEM;
        else {
            *s = (ClientBuffer){m, p, length};
            m->Buffer = p;
        }
    }
    leave();
    return error;
}

u32 WIN(I_RpcSendReceive, 4) I_RpcSendReceive(RPC_MESSAGE *m) {
    if (!m || !m->RpcInterfaceInformation)
        return INVALID;
    enter();
    ClientBuffer *s = client_slot(m);
    if (!s || s->data != m->Buffer || s->capacity < m->BufferLength) {
        leave();
        return INVALID;
    }
    void *request = s->data;
    s->data = NULL;
    leave();
    const RPC_SERVER_INTERFACE *spec = m->RpcInterfaceInformation;
    void *response;
    u32 size;
    u32 error = wxe_rpc_call(m->Handle, &spec->InterfaceId, m->ProcNum & 0x7fff,
                             request, m->BufferLength, &response, &size);
    enter();
    if (error)
        s->data = request;
    else {
        wxe_rpc_free(request);
        s->data = m->Buffer = response;
        s->capacity = m->BufferLength = size;
    }
    leave();
    return error;
}
static Call *current_call(const RPC_MESSAGE *m) {
    Call *call = active_binding(0);
    return call && call->message == m ? call : NULL;
}
void wxe_rpc_fault(RPC_MESSAGE *m, u32 status) {
    Call *current = current_call(m);
    if (current)
        current->fault = status ? status : FAILED;
}
u32 WIN(I_RpcGetBuffer, 4) I_RpcGetBuffer(RPC_MESSAGE *m) {
    Call *current = current_call(m);
    if (!current)
        return allocate_client(m);
    if (m->BufferLength > WXE_RPC_MAX_BYTES)
        return current->fault = BAD_STUB_DATA;
    void *p = wxe_rpc_alloc(m->BufferLength ? m->BufferLength : 1);
    if (!p)
        return current->fault = NOMEM;
    wxe_rpc_free(current->result);
    current->result = m->Buffer = p;
    current->capacity = m->BufferLength;
    return 0;
}
u32 WIN(I_RpcFreeBuffer, 4) I_RpcFreeBuffer(RPC_MESSAGE *m) {
    Call *current = current_call(m);
    if (!current) {
        enter();
        ClientBuffer *s = m ? client_slot(m) : NULL;
        if (!s || !s->data || s->data != m->Buffer) {
            leave();
            return INVALID;
        }
        wxe_rpc_free(s->data);
        s->owner = s->data = m->Buffer = NULL;
        s->capacity = m->BufferLength = 0;
        leave();
        return 0;
    }
    wxe_rpc_free(current->result);
    current->result = m->Buffer = NULL;
    current->capacity = m->BufferLength = 0;
    return 0;
}
// ncalrpc supplies the effective uid and gid in the kernel-owned packet,
// never in NDR data. A caller of another user reaches only the services of
// the system. The kernel then runs this thread with the caller's rights.
static int matching_principal(const Call *current) {
    u32 local;
    return current->service == WINNT && WxeCurrentPrincipal(&local) && local == current->principal;
}
static int become_caller(const Call *current) {
    return current->service == WINNT && !WxeRpc(IMPERSONATE, current->id, 0, 0);
}
static void stop_impersonating(Call *current) {
    if (current->impersonating >= FOREIGN) run_as_process();
    current->impersonating = 0;
}
int wxe_com_call_identity(u32 *out); // in remote.h, for calls of COM objects
void wxe_com_call_revert(void);
int wxe_thread_is_limited(void);
int wxe_thread_names_root(void); // in token.c, for a thread that uses the token of root
void wxe_thread_forget_root(void);
int wxe_rpc_thread_identity(u32 *out) {
    if (wxe_thread_names_root()) {
        *out = 0;
        return 1;
    }
    Call *current = active_binding(0);
    if (!current)
        return wxe_com_call_identity(out);
    if (!current->impersonating || (current->impersonating != NAMED && !matching_principal(current)))
        return 0;
    *out = current->principal;
    return 1;
}
// Whether this thread only names root and has kept the account of the service. It
// then looks at files and keys as that account, and the kernel checks its rights.
int wxe_thread_only_names(void) {
    if (wxe_thread_names_root()) return 1;
    const Call *current = active_binding(0);
    return current && current->impersonating == NAMED;
}
// The call that this thread answers, 0 for none.
u32 wxe_rpc_call_number(void) {
    const Call *current = active_binding(0);
    return current ? (u32)current->id : 0;
}
u32 wxe_com_call_level(void);
// The level of the caller's token. Callers of the own user are only identified.
u32 wxe_rpc_thread_level(void) {
    const int root = wxe_thread_names_root();
    if (root) return (u32)root;
    const Call *current = active_binding(0);
    if (!current) return wxe_com_call_level();
    // For root the thread acts with the rights of the service, for a sandbox of
    // root with none of both.
    return current->impersonating == FOREIGN || (current->impersonating == NAMED && !wxe_thread_is_limited()) ? 2 : 1;
}
void wxe_rpc_revert(void) {
    Call *current = active_binding(0);
    if (current)
        stop_impersonating(current);
    else
        wxe_com_call_revert();
}
u32 WIN(RpcBindingInqAuthClientW, 24)
    RpcBindingInqAuthClientW(Handle id, void **privs, u16 **name, u32 *level, u32 *service, u32 *authz) {
    Call *current = active_binding(id);
    if (!current)
        return BAD_HANDLE;
    if (name)
        return UNSUPPORTED; // No registered named server principal.
    if (!current->service)
        return 1746; // RPC_S_BINDING_HAS_NO_AUTH
    if (privs) {
        // The kernel only tells the name of the user a thread runs as.
        const int foreign = !matching_principal(current);
        char local[257] = "root";
        u32 n = 4;
        // Nobody becomes root to learn this name.
        if (!foreign || (current->principal & 0xffff)) {
            if (current->impersonating == NAMED || (foreign && !become_caller(current)))
                return DENIED;
            n = foreign && !matching_principal(current) ? 0 : WxeLocalUserName(local, 256);
            if (foreign) run_as_process();
            if (!n) return DENIED;
        }
        if (!n || n > 256)
            return 1332;
        local[n] = 0;
        if (!MultiByteToWideChar(65001, 0, local, -1, current->name, 257))
            return 1332;
        *privs = current->name;
    }
    if (level) *level = PRIVACY;
    if (service) *service = current->service;
    if (authz) *authz = 0;
    return 0;
}
u32 WIN(RpcImpersonateClient, 4) RpcImpersonateClient(Handle id) {
    Call *current = active_binding(id);
    if (!current)
        return id ? BAD_HANDLE : 1725;
    if (current->impersonating)
        return 0;
    if (matching_principal(current))
        current->impersonating = 1;
    else if (become_caller(current))
        current->impersonating = matching_principal(current) ? FOREIGN : NAMED;
    else
        return DENIED;
    return 0;
}
u32 WIN(RpcRevertToSelf, 0) RpcRevertToSelf(void) {
    if (!active_binding(0))
        return 1725;
    wxe_rpc_revert();
    return 0;
}

static int same_syntax(const WxeRpcSyntax *a, const WxeRpcSyntax *b) {
    for (unsigned i = 0; i < 16; ++i)
        if (a->uuid[i] != b->uuid[i])
            return 0;
    return a->major == b->major && a->minor == b->minor;
}
static u32 deliver(WxePacket *p, Call *current) {
    Interface *slot = NULL;
    enter();
    for (unsigned i = 0; i < MAX_INTERFACES; ++i) {
        Interface *s = &interfaces[i];
        if (s->spec && same_syntax(&s->spec->InterfaceId, &p->iid)) {
            slot = s;
            break;
        }
    }
    if (!slot) {
        leave();
        return NO_INTERFACE;
    }
    if ((slot->flags & 8) && (p->service != WINNT ||
        !(registered_services & ((1u << WINNT) | (1u << NEGOTIATE))))) {
        leave();
        return DENIED;
    }
    if (slot->restricted && WxeRpc(CHECK_INTERFACE, slot - interfaces, p->id, 0)) {
        leave();
        return DENIED;
    }
    ++slot->active;
    leave();
    RPC_SERVER_INTERFACE *spec = slot->spec;
    RPC_DISPATCH_TABLE *table = spec->DispatchTable;
    RPC_MESSAGE m = {0};
    m.Handle = 0x57000000u | (p->id & 0x00ffffff);
    m.DataRepresentation = 0x10; // NDR little endian / ASCII / IEEE
    m.Buffer = current->input;
    m.BufferLength = p->size;
    m.ProcNum = p->proc;
    m.TransferSyntax = &spec->TransferSyntax;
    m.RpcInterfaceInformation = spec;
    m.ManagerEpv = slot->epv ? slot->epv : spec->DefaultManagerEpv;
    current->message = &m;
    current->service = p->service;
    current->principal = p->principal;
    current->id = p->id;
    current->impersonating = 0;
    current->fault = current->capacity = 0;
    current->result = NULL;
    __atomic_store_n(&current->thread, GetCurrentThreadId(), __ATOMIC_RELEASE);
    u32 error = 0;
    if (p->size > slot->limit || p->proc >= table->DispatchTableCount || !table->DispatchTable[p->proc])
        error = 1745; // RPC_S_PROCNUM_OUT_OF_RANGE
    else if (slot->check && (!p->service && !(slot->flags & 16)))
        error = DENIED;
    else {
#ifdef _M_IX86
        error = wxe_rpc_dispatch(table->DispatchTable[p->proc], &m, slot->check);
#else
        if (slot->check) error = slot->check(spec, m.Handle);
        if (!error) table->DispatchTable[p->proc](&m);
#endif
        if (!error) error = current->fault;
        // A void stub can leave the request pointer untouched without
        // allocating a reply. serve() sends only current->result, never input.
        int empty_reply = !current->result && m.Buffer == current->input && !m.BufferLength;
        if (!error && !empty_reply &&
            (m.Buffer != current->result || m.BufferLength > current->capacity))
            error = BAD_STUB_DATA;
    }
    stop_impersonating(current);
    wxe_thread_forget_root();
    current->name[0] = 0;
    __atomic_store_n(&current->thread, 0, __ATOMIC_RELEASE);
    current->message = NULL;
    p->size = error ? 0 : m.BufferLength;
    enter();
    --slot->active;
    leave();
    tell_watchers();
    return error;
}
static u32 __stdcall serve(void *arg) {
    Call *current = arg;
    for (;;) {
        u32 seen = news_number();
        enter();
        u32 active = listening;
        leave();
        if (!active)
            break;
        WxePacket p;
        u32 status = WxeRpc(RECEIVE, 0, (Handle)&p, (Handle)current->input);
        if (status == PENDING) {
            news_wait(seen, 0, NULL, NEWS_ANSWER);
            continue;
        }
        if (status)
            break;
        p.status = deliver(&p, current);
        if (p.status)
            p.size = 0;
        WxeRpc(REPLY, (Handle)&p, (Handle)current->result, 0);
        wxe_rpc_free(current->result);
        current->result = NULL;
    }
    wxe_rpc_free(current->input);
    enter();
    current->input = NULL;
    if (listening)
        WxeRpc(LISTEN, 0, 0, 0);
    listening = 0;
    --running;
    leave();
    tell_watchers();
    return 0;
}
u32 WIN(RpcServerUseProtseqEpW, 16)
    RpcServerUseProtseqEpW(const u16 *protseq, u32 max_calls, const u16 *ep, const void *sd) {
    (void)max_calls;
    if (!local(protseq) || protseq[7])
        return BAD_PROTOCOL;
    if (!length(ep, 0))
        return BAD_ENDPOINT;
    enter();
    u32 result = WxeRpc(RESERVE, (Handle)ep, (Handle)sd, 0);
    if (!result && listening)
        result = WxeRpc(LISTEN, 1, 0, 0);
    leave();
    return result;
}
u32 WIN(RpcServerUseProtseqEpA, 16)
    RpcServerUseProtseqEpA(const char *protseq, u32 max_calls, const char *ep, const void *sd) {
    u16 endpoint[MAX_NAME + 1];
    if (!local_ansi(protseq))
        return BAD_PROTOCOL;
    if (!ep || !MultiByteToWideChar(0, 0, ep, -1, endpoint, MAX_NAME + 1))
        return BAD_ENDPOINT;
    return RpcServerUseProtseqEpW(L"ncalrpc", max_calls, endpoint, sd);
}
u32 WIN(RpcServerRegisterAuthInfoW, 16)
    RpcServerRegisterAuthInfoW(const u16 *principal, u32 service, void *key_fn, void *key_arg) {
    if (service != WINNT && service != NEGOTIATE && service != GSS_KERBEROS)
        return BAD_AUTH;
    if ((principal && *principal) || key_fn || key_arg)
        return UNSUPPORTED;
    enter();
    // A server can advertise multiple services before starting its listener.
    // Registration grants no credentials. Only WINNT and Negotiate can match
    // a local peer. Kerberos bindings still require a ticket provider.
    registered_services |= 1u << service;
    leave();
    return 0;
}
u32 WIN(RpcServerRegisterIf3, 32)
    RpcServerRegisterIf3(RPC_SERVER_INTERFACE *spec, const void *type, void *epv, u32 flags,
                         u32 max_calls, u32 max_size, Check check, const void *sd) {
    static const WxeRpcSyntax ndr = {
        {4, 0x5d, 0x88, 0x8a, 0xeb, 0x1c, 0xc9, 0x11, 0x9f, 0xe8, 8, 0, 0x2b, 0x10, 0x48, 0x60},
        2, 0
    };
    (void)max_calls;
    if (!spec || spec->Length < sizeof(*spec) || !spec->DispatchTable ||
        !spec->DispatchTable->DispatchTable || !spec->DispatchTable->DispatchTableCount)
        return INVALID;
    if (type || (flags & ~(8u | 16u | 32u | 64u)))
        return UNSUPPORTED;
    if (!same_syntax(&spec->TransferSyntax, &ndr))
        return BAD_SYNTAX;
    enter();
    Interface *slot = NULL;
    for (unsigned i = 0; i < MAX_INTERFACES; ++i) {
        Interface *s = &interfaces[i];
        if (s->spec && same_syntax(&s->spec->InterfaceId, &spec->InterfaceId)) {
            leave();
            return ALREADY_REGISTERED;
        }
        if (!s->spec)
            slot = s;
    }
    u32 error = slot ? 0 : NOMEM;
    if (slot && sd)
        error = WxeRpc(SET_INTERFACE, slot - interfaces, (Handle)sd, 0);
    if (!error)
        *slot = (Interface){spec, epv, check, flags, max_size ? max_size : WXE_RPC_MAX_BYTES, 0, !!sd};
    leave();
    return error;
}
u32 WIN(RpcServerRegisterIf2, 28)
    RpcServerRegisterIf2(RPC_SERVER_INTERFACE *spec, const void *type, void *epv, u32 flags,
                         u32 max_calls, u32 max_size, Check check) {
    return RpcServerRegisterIf3(spec, type, epv, flags, max_calls, max_size, check, NULL);
}
u32 WIN(RpcServerRegisterIf, 12)
    RpcServerRegisterIf(RPC_SERVER_INTERFACE *spec, const void *type, void *epv) {
    return RpcServerRegisterIf2(spec, type, epv, 0, 0, 0, NULL);
}
u32 WIN(RpcServerRegisterIfEx, 24)
    RpcServerRegisterIfEx(RPC_SERVER_INTERFACE *spec, const void *type, void *epv, u32 flags, u32 max_calls, Check check) {
    return RpcServerRegisterIf2(spec, type, epv, flags, max_calls, 0, check);
}
u32 WIN(RpcServerUnregisterIf, 12) RpcServerUnregisterIf(void *spec, const void *type, int wait) {
    if (type)
        return UNSUPPORTED;
    u32 *place = wait ? watch() : NULL;
    for (;;) {
        u32 seen = news_number();
        enter();
        int active = 0, found = 0;
        for (unsigned i = 0; i < MAX_INTERFACES; ++i) {
            Interface *s = &interfaces[i];
            if (s->spec && (!spec || s->spec == spec)) {
                ++found;
                active |= !!s->active;
            }
        }
        if (!active)
            for (unsigned i = 0; i < MAX_INTERFACES; ++i)
                if (!spec || interfaces[i].spec == spec) {
                    if (interfaces[i].restricted)
                        WxeRpc(SET_INTERFACE, i, 0, 0);
                    interfaces[i] = (Interface){0};
                }
        leave();
        if (!active || !wait || active_binding(0)) {
            unwatch(place);
            return active ? BUSY : found ? 0 : NO_INTERFACE;
        }
        news_wait(seen, 0, NULL, place ? NEWS_ANSWER : NEWS_LOOP);
    }
}
u32 WIN(RpcMgmtWaitServerListen, 0) RpcMgmtWaitServerListen(void) {
    if (active_binding(0))
        return BUSY;
    u32 *place = watch();
    for (;;) {
        u32 seen = news_number();
        enter();
        u32 active = running;
        leave();
        if (!active) {
            unwatch(place);
            return 0;
        }
        news_wait(seen, 0, NULL, place ? NEWS_ANSWER : NEWS_LOOP);
    }
}
u32 WIN(RpcServerListen, 12) RpcServerListen(u32 minimum, u32 maximum, int async) {
    if (!maximum || minimum > maximum)
        return INVALID;
    enter();
    if (running) {
        leave();
        return LISTENING;
    }
    u32 error = WxeRpc(LISTEN, 1, 0, 0);
    if (!error) {
        listening = 1;
        for (u32 i = 0; i < maximum && i < MAX_WORKERS; ++i) {
            Call *call = &workers[i];
            call->input = wxe_rpc_alloc(WXE_RPC_MAX_BYTES);
            if (!call->input)
                break;
            Handle thread = CreateThread(NULL, 0, serve, call, 0, NULL);
            if (!thread) {
                wxe_rpc_free(call->input);
                call->input = NULL;
                break;
            }
            ++running;
            dispatch_close(thread);
        }
        if (!running) {
            WxeRpc(LISTEN, 0, 0, 0);
            listening = 0;
            error = NOMEM;
        }
    }
    leave();
    return error || async ? error : RpcMgmtWaitServerListen();
}
u32 WIN(RpcMgmtStopServerListening, 4) RpcMgmtStopServerListening(Handle id) {
    if (id)
        return UNSUPPORTED;
    enter();
    u32 status = listening ? WxeRpc(LISTEN, 0, 0, 0) : NOT_LISTENING;
    if (!status)
        listening = 0;
    leave();
    return status;
}
