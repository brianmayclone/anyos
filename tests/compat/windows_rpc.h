// SPDX-License-Identifier: MIT
// Both ABIs use the actual RPCRT4 imports, including the low-level call path.
#pragma once
#include "../../libs/libwxecore/win32/rpc.h"
#define RPC_IMPORT __declspec(dllimport) unsigned __stdcall
typedef unsigned (__stdcall *RpcCheck)(void *, uintptr_t);
RPC_IMPORT UuidCreate(void *);
RPC_IMPORT UuidToStringW(const void *, uint16_t **);
RPC_IMPORT RpcStringFreeW(uint16_t **);
RPC_IMPORT RpcStringBindingComposeW(const uint16_t *, const uint16_t *, const uint16_t *,
                                    const uint16_t *, const uint16_t *, uint16_t **);
RPC_IMPORT RpcBindingFromStringBindingW(const uint16_t *, uintptr_t *);
RPC_IMPORT RpcBindingToStringBindingW(uintptr_t, uint16_t **);
RPC_IMPORT RpcBindingFree(uintptr_t *);
RPC_IMPORT RpcBindingSetAuthInfoW(uintptr_t, const uint16_t *, unsigned, unsigned, void *, unsigned);
RPC_IMPORT RpcBindingInqAuthClientW(uintptr_t, void **, uint16_t **, unsigned *, unsigned *, unsigned *);
RPC_IMPORT RpcImpersonateClient(uintptr_t);
RPC_IMPORT RpcRevertToSelf(void);
RPC_IMPORT RpcMgmtIsServerListening(uintptr_t);
RPC_IMPORT RpcServerUseProtseqEpW(const uint16_t *, unsigned, const uint16_t *, const void *);
RPC_IMPORT RpcServerRegisterAuthInfoW(const uint16_t *, unsigned, void *, void *);
RPC_IMPORT RpcServerRegisterIf2(RPC_SERVER_INTERFACE *, const void *, void *, unsigned, unsigned,
                               unsigned, RpcCheck);
RPC_IMPORT RpcServerUnregisterIf(void *, const void *, int);
RPC_IMPORT RpcServerListen(unsigned, unsigned, int);
RPC_IMPORT RpcMgmtWaitServerListen(void);
RPC_IMPORT RpcMgmtStopServerListening(uintptr_t);
RPC_IMPORT I_RpcSendReceive(RPC_MESSAGE *);
#undef RPC_IMPORT

static uintptr_t rpc_binding;
static void __stdcall rpc_dispatch(RPC_MESSAGE *);
static RPC_DISPATCH_FUNCTION rpc_functions[] = {rpc_dispatch};
static RPC_DISPATCH_TABLE rpc_table = {1, rpc_functions, 0};
static RPC_SERVER_INTERFACE rpc_spec = {
    sizeof(RPC_SERVER_INTERFACE),
    {{0xe3,0x68,0x39,0x91,0x5f,0x25,0x44,0x46,0x9c,0x1e,0x74,0x1e,0x85,0x9b,0x46,0xb7},1,0},
    {{0x04,0x5d,0x88,0x8a,0xeb,0x1c,0xc9,0x11,0x9f,0xe8,0x08,0x00,0x2b,0x10,0x48,0x60},2,0},
    &rpc_table, 0, NULL, NULL, NULL, 0
};
#include "windows_ndr.h"

__declspec(dllimport) int __stdcall GetUserNameW(uint16_t *, unsigned *);
__declspec(dllimport) int __stdcall OpenThreadToken(uintptr_t, unsigned, int, uintptr_t *);
__declspec(dllimport) int __stdcall GetTokenInformation(uintptr_t, unsigned, void *, unsigned, unsigned *);

static int rpc_identity(uintptr_t binding) {
    typedef int (__stdcall *ToText)(const void *, uint16_t **);
    typedef int (__stdcall *ToSid)(const uint16_t *, void **);
    typedef int (__stdcall *Equal)(const void *, const void *);
    uintptr_t module = GetModuleHandleA("advapi32.dll");
    typedef int (__stdcall *Enumerate)(const void *, unsigned, unsigned *, void ***);
    Enumerate wide_query = GetProcAddress(module, "CredEnumerateW");
    Enumerate narrow_query = GetProcAddress(module, "CredEnumerateA");
    unsigned count = 1;
    void **entries = (void **)1;
    if (!wide_query || !narrow_query || wide_query(L"WXE.Test*", 0, &count, &entries) ||
        GetLastError() != 1168 || count || entries ||
        narrow_query(NULL, 1, &count, &entries) || GetLastError() != 1168 ||
        wide_query(L"WXE.Test*", 1, &count, &entries) || GetLastError() != 1004 ||
        wide_query(NULL, 2, &count, &entries) || GetLastError() != 1004 ||
        wide_query(NULL, 0, &count, NULL) || GetLastError() != 87)
        return 0;
    ToText text = GetProcAddress(module, "ConvertSidToStringSidW");
    ToSid sid = GetProcAddress(module, "ConvertStringSidToSidW");
    Equal equal = GetProcAddress(module, "EqualSid");
    uintptr_t thread = UINTPTR_MAX - 1, token = 0, temp;
    uint16_t name[257], *string = NULL;
    unsigned chars = 257, n, type;
    void *client = NULL, *copy = NULL;
    if (!text || !sid || !equal || !GetUserNameW(name, &chars) || chars < 2 ||
        RpcBindingInqAuthClientW(binding, &client, NULL, NULL, NULL, NULL) || !client ||
        OpenThreadToken(thread, 8, 1, &temp) || GetLastError() != 1008)
        return 0;
    for (unsigned i = 0; i < chars; ++i)
        if (((uint16_t *)client)[i] != name[i])
            return 0;
    uintptr_t user[8], process[8];
    if (!RpcImpersonateClient(binding + 1) || RpcImpersonateClient(binding) ||
        OpenThreadToken(thread, 0x1000000, 1, &temp) || GetLastError() != 5 ||
        !OpenThreadToken(thread, 0xf01ff, 1, &temp) || !CloseHandle(temp) || // TOKEN_ALL_ACCESS
        !OpenThreadToken(thread, 8, 1, &token) ||
        !GetTokenInformation(token, 8, &type, sizeof type, &n) || type != 2 ||
        !GetTokenInformation(token, 1, user, sizeof user, &n) ||
        !GetTokenInformation((uintptr_t)-4, 1, process, sizeof process, &n) ||
        !equal((void *)user[0], (void *)process[0]) ||
        RpcRevertToSelf() || OpenThreadToken(thread, 8, 0, &temp) || GetLastError() != 1008 ||
        !CloseHandle(token))
        return 0;
    if (!text((void *)user[0], &string) || !sid(string, &copy) ||
        !equal(copy, (void *)process[0]) || LocalFree(string) || LocalFree(copy))
        return 0;
    if (sid(L"S-1-5-7unexpected", &copy) || copy ||
        !sid(L"S-1-0x123456789abc-4294967295", &copy) || !text(copy, &string))
        return 0;
    int (__stdcall *ansi)(const void *, char **) = GetProcAddress(module, "ConvertSidToStringSidA");
    char *narrow = (char *)1;
    if (!ansi || ansi(NULL, &narrow) || narrow || GetLastError() != 1337 ||
        ansi(copy, NULL) || GetLastError() != 87 || !ansi(copy, &narrow) || !narrow)
        return 0;
    static const uint16_t wide[] = L"S-1-0x123456789abc-4294967295";
    for (unsigned i = 0; i < sizeof wide / 2; ++i)
        if (string[i] != wide[i] || narrow[i] != wide[i])
            return 0;
    return !LocalFree(narrow) && !LocalFree(copy) && !LocalFree(string);
}

static volatile unsigned rpc_checks;
static unsigned __stdcall rpc_check(void *spec, uintptr_t binding) {
    ++rpc_checks;
    unsigned level, service, authz;
    if (spec != &rpc_spec ||
        RpcBindingInqAuthClientW(binding, NULL, NULL, &level, &service, &authz) ||
        level != 6 || service != 10 || authz != 0 || !rpc_identity(binding))
        return 5;
    return 0;
}
static void __stdcall rpc_dispatch(RPC_MESSAGE *m) {
    if (m->DataRepresentation != 0x10 || m->ProcNum || m->BufferLength != 4 ||
        m->RpcInterfaceInformation != &rpc_spec)
        return;
    unsigned arg = *(unsigned *)m->Buffer;
    m->BufferLength = 8;
    if (!I_RpcGetBuffer(m)) {
        ((unsigned *)m->Buffer)[0] = arg + 7;
        ((unsigned *)m->Buffer)[1] = ~arg;
    }
}
static int rpc_exchange(uintptr_t binding, unsigned proc, unsigned expected) {
    static RPC_MESSAGE m;
    m.Handle = binding;
    m.RpcInterfaceInformation = &rpc_spec;
    m.BufferLength = 4;
    m.ProcNum = proc;
    if (I_RpcGetBuffer(&m))
        return 0;
    *(unsigned *)m.Buffer = 1234;
    unsigned result = I_RpcSendReceive(&m);
    int ok = result == expected && (result || (m.BufferLength == 8 &&
        ((unsigned *)m.Buffer)[0] == 1241 && ((unsigned *)m.Buffer)[1] == ~1234u));
    return !I_RpcFreeBuffer(&m) && ok;
}
static int test_rpc(void) {
    static const uint16_t endpoint[] = L"WXE_rpc_check";
    static const uint16_t complete[] = L"ncalrpc:[WXE_rpc_check]";
    unsigned char uuid[16];
    uint16_t *text = NULL;
    if (!RpcImpersonateClient(0) || !RpcRevertToSelf() || UuidCreate(uuid) || (uuid[7] & 0xf0) != 0x40 || (uuid[8] & 0xc0) != 0x80 ||
        UuidToStringW(uuid, &text) || !text || text[8] != '-' || text[14] != '4' ||
        text[36] || RpcStringFreeW(&text) || text)
        return 2371;
    if (!RpcStringBindingComposeW(NULL, L"ncacn_ip_tcp", NULL, endpoint, NULL, &text) ||
        !RpcStringBindingComposeW(NULL, L"ncalrpc", L"remote", endpoint, NULL, &text) ||
        RpcStringBindingComposeW(NULL, L"ncalrpc", NULL, endpoint, NULL, &text) ||
        RpcBindingFromStringBindingW(text, &rpc_binding) || RpcStringFreeW(&text) ||
        RpcBindingToStringBindingW(rpc_binding, &text))
        return 2372;
    for (unsigned i = 0; i < sizeof complete / sizeof *complete; ++i)
        if (text[i] != complete[i])
            return 2373;
    void *descriptor;
    if (RpcStringFreeW(&text) || !RpcMgmtIsServerListening(rpc_binding) ||
        !ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"D:(A;;GRGWGX;;;WD)S:(ML;OICI;NW;;;LW)", 1, &descriptor, NULL) ||
        RpcServerUseProtseqEpW(L"ncalrpc", 1, endpoint, descriptor) || LocalFree(descriptor) ||
        RpcServerUseProtseqEpW(L"ncalrpc", 1, endpoint, NULL) != 1740)
        return 2374;
    uintptr_t denied, higher;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"D:(D;;GA;;;WD)", 1, &descriptor, NULL) ||
        RpcServerUseProtseqEpW(L"ncalrpc", 1, L"WXE_rpc_denied", descriptor) ||
        LocalFree(descriptor) ||
        RpcBindingFromStringBindingW(L"ncalrpc:[WXE_rpc_denied]", &denied) ||
        !ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"D:(A;;GA;;;WD)S:(ML;;NW;;;SI)", 1, &descriptor, NULL) ||
        RpcServerUseProtseqEpW(L"ncalrpc", 1, L"WXE_rpc_system", descriptor) ||
        LocalFree(descriptor) ||
        RpcBindingFromStringBindingW(L"ncalrpc:[WXE_rpc_system]", &higher))
        return 2375;
    if (!RpcServerRegisterAuthInfoW(L"unverified", 9, NULL, NULL) ||
        !RpcServerRegisterAuthInfoW(L"unverified", 16, NULL, NULL) ||
        RpcServerRegisterAuthInfoW(NULL, 16, NULL, NULL) ||
        RpcServerRegisterIf2(&rpc_spec, NULL, NULL, 8 | 32, 1, 16, rpc_check) ||
        RpcMgmtIsServerListening(0) != 1715 || RpcServerListen(1, 1, 1) ||
        RpcMgmtIsServerListening(rpc_binding) || RpcMgmtIsServerListening(0))
        return 2376;
    if (RpcMgmtIsServerListening(denied) != 5 || !rpc_exchange(denied, 0, 5) ||
        !rpc_exchange(higher, 0, 5) || RpcBindingFree(&higher) ||
        RpcBindingFree(&denied) || !rpc_exchange(rpc_binding, 0, 5))
        return 2377;
    // A Kerberos-only registration cannot authorize a local WINNT call.
    if (RpcBindingSetAuthInfoW(rpc_binding, NULL, 6, 10, NULL, 0) ||
        !rpc_exchange(rpc_binding, 0, 5) ||
        RpcBindingSetAuthInfoW(rpc_binding, NULL, 6, 16, NULL, 0) != 1747 ||
        RpcServerRegisterAuthInfoW(L"", 9, NULL, NULL) ||
        RpcServerRegisterAuthInfoW(NULL, 10, NULL, NULL) ||
        RpcServerRegisterAuthInfoW(NULL, 16, NULL, NULL) ||
        !RpcBindingSetAuthInfoW(rpc_binding, NULL, 6, 10, uuid, 0) ||
        !RpcBindingSetAuthInfoW(rpc_binding, L"unverified", 6, 9, NULL, 0) ||
        RpcBindingSetAuthInfoW(rpc_binding, L"", 6, 9, NULL, 0) ||
        !rpc_exchange(rpc_binding, 2, 1745) || !rpc_exchange(rpc_binding, 0, 0))
        return 2378;
    // A named server must be the account that owns local endpoints here.
    typedef unsigned (__stdcall *AuthEx)(uintptr_t, const uint16_t *, unsigned, unsigned, void *, unsigned,
                                         const unsigned *);
    AuthEx auth_ex = GetProcAddress(GetModuleHandleA("Rpcrt4.dll"), "RpcBindingSetAuthInfoExW");
    unsigned qos[] = {1, 0, 0, 3}, bad_qos[] = {0, 0, 0, 3};
    if (!auth_ex || auth_ex(rpc_binding, NULL, 6, 10, NULL, 10, qos) ||
        auth_ex(rpc_binding, NULL, 6, 10, NULL, 0, bad_qos) != 87 ||
        !auth_ex(rpc_binding, L"unverified", 6, 10, NULL, 0, qos) ||
        !auth_ex(rpc_binding, L"NT AUTHORITY\\SYSTEMS", 6, 10, NULL, 0, qos) ||
        !rpc_exchange(rpc_binding, 0, 0))
        return 2375;
    typedef unsigned (__stdcall *Register3)(RPC_SERVER_INTERFACE *, const void *, void *,
                                           unsigned, unsigned, unsigned, RpcCheck, const void *);
    Register3 register3 = GetProcAddress(GetModuleHandleA("Rpcrt4.dll"), "RpcServerRegisterIf3");
    unsigned checked = rpc_checks;
    if (!register3 || !checked || RpcServerUnregisterIf(&rpc_spec, NULL, 1) ||
        !ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"D:(D;;GA;;;WD)", 1, &descriptor, NULL) ||
        register3(&rpc_spec, NULL, NULL, 8, 1234, ~0u, rpc_check, descriptor) ||
        LocalFree(descriptor) || !rpc_exchange(rpc_binding, 0, 5) || rpc_checks != checked)
        return 2380;
    if (RpcServerUnregisterIf(&rpc_spec, NULL, 1) ||
        !ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"D:(A;;GA;;;WD)", 1, &descriptor, NULL) ||
        register3(&rpc_spec, NULL, NULL, 8, 1, 16, rpc_check, descriptor) ||
        LocalFree(descriptor) || !rpc_exchange(rpc_binding, 0, 0) || rpc_checks != checked + 1 ||
        RpcServerUnregisterIf(&rpc_spec, NULL, 1) ||
        register3(&rpc_spec, NULL, NULL, 8, 1, 16, rpc_check, NULL) ||
        !rpc_exchange(rpc_binding, 0, 0) || rpc_checks != checked + 2)
        return 2381;
    int ndr = test_ndr();
    if (ndr)
        return ndr;
    uintptr_t old = rpc_binding;
    if (RpcServerUnregisterIf(&rpc_spec, NULL, 1) || !rpc_exchange(rpc_binding, 0, 1717) ||
        RpcMgmtStopServerListening(0) || RpcMgmtWaitServerListen() ||
        RpcMgmtIsServerListening(rpc_binding) != 1715 || RpcBindingFree(&rpc_binding) ||
        rpc_binding || RpcMgmtIsServerListening(old) != 1702)
        return 2379;
    return 0;
}
