// SPDX-License-Identifier: MIT
// A service of the system account serves an ordinary account. Start it as
// root with the argument `serve`, then without one from an ordinary account.
// Exit code 0: the service answered with the rights of its caller, endpoints
// without a list for the caller stayed closed, and the caller could register
// a type library for itself.
// With `holds` the service acts for its caller for 30 seconds. `which` ends with
// the number of its thread meanwhile. The caller must not be able to end it.
// `opens` tries that with the functions of Windows and ends with 0 if all refuse.
#include "../../libs/libwxecore/win32/rpc.h"
#define API __declspec(dllimport) unsigned
typedef uint16_t W;
API RpcServerUseProtseqEpW(const W *, unsigned, const W *, const void *);
API RpcServerRegisterIf(RPC_SERVER_INTERFACE *, const void *, void *);
API RpcServerListen(unsigned, unsigned, int);
API RpcMgmtStopServerListening(uintptr_t);
API RpcMgmtWaitServerListen(void);
API RpcBindingFromStringBindingW(const W *, uintptr_t *);
API RpcBindingSetAuthInfoW(uintptr_t, const W *, unsigned, unsigned, void *, unsigned);
API RpcBindingFree(uintptr_t *);
API RpcImpersonateClient(uintptr_t);
API RpcRevertToSelf(void);
API I_RpcSendReceive(RPC_MESSAGE *);
API ConvertStringSecurityDescriptorToSecurityDescriptorW(const W *, unsigned, void **, unsigned *);
API GetUserNameW(W *, unsigned *);
API RegCreateKeyExW(uintptr_t, const W *, unsigned, W *, unsigned, unsigned, const void *, uintptr_t *, unsigned *);
API RegSetValueExW(uintptr_t, const W *, unsigned, unsigned, const void *, unsigned);
API RegDeleteTreeW(uintptr_t, const W *);
API RegCloseKey(uintptr_t);
API CoInitializeEx(void *, unsigned);
API CoCreateInstance(const void *, void *, unsigned, const void *, void **);
API CreateDirectoryW(const W *, const void *);
API GetLastError(void);
API LoadTypeLibEx(const W *, unsigned, void **);
API RegisterTypeLibForUser(void *, const W *, const W *);
API UnRegisterTypeLibForUser(const void *, W, W, unsigned, unsigned);
API QueryPathOfRegTypeLib(const void *, W, W, unsigned, W **);
API WaitForSingleObject(void *, unsigned);
API SetEvent(void *);
__declspec(dllimport) void *CreateEventW(void *, int, int, const W *);
__declspec(dllimport) const W *GetCommandLineW(void);
__declspec(dllimport) void Sleep(unsigned);
API GetCurrentThreadId(void);
API GetCurrentProcessId(void);
__declspec(dllimport) void *OpenThread(unsigned, int, unsigned);
__declspec(dllimport) void *OpenProcess(unsigned, int, unsigned);
__declspec(dllimport) __declspec(noreturn) void ExitProcess(unsigned);

enum { WINNT = 10, PRIVACY = 6, HKLM = 0x80000002u, HKCU = 0x80000001u, STOP = 99, ASK = 1, HOLD = 2, WHICH = 3, WHOSE = 4 };
enum { AS_CALLER = 1, NO_WRITE = 2, COM_WORKS = 4, BACK = 8, WRITES = 16, ALL = 31 };
static void *finished;
static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
// Whether this thread may write below HKEY_LOCAL_MACHINE, a right of the system account
static int writes(void) {
    uintptr_t key;
    if (RegCreateKeyExW(HKLM, L"SOFTWARE\\WXE account test", 0, 0, 0, 0x20006, 0, &key, 0)) return 0;
    RegCloseKey(key);
    return 1;
}
static void user(W out[64]) {
    unsigned n = 64;
    if (!GetUserNameW(out, &n)) out[0] = 0;
}
static unsigned serve(void) {
    static const unsigned document[4] = {0x88d96a05, 0x11d4f192, 0x40005fa6, 0xe5513296}, // DOMDocument60
        unknown[4] = {0, 0, 0xc0, 0x46000000};
    W before[64], during[64], after[64];
    unsigned found = 0;
    void *object = 0;
    CoInitializeEx(0, 0);
    user(before);
    if (RpcImpersonateClient(0)) return 0;
    user(during);
    if (during[0] && !same(before, during)) found |= AS_CALLER;
    if (!writes()) found |= NO_WRITE;
    if (!CoCreateInstance(document, 0, 1, unknown, &object)) {
        found |= COM_WORKS;
        (*(unsigned (***)(void *))object)[2](object);
    }
    if (RpcRevertToSelf()) return 0;
    user(after);
    if (same(before, after)) found |= BACK;
    if (writes()) found |= WRITES;
    RegDeleteTreeW(HKLM, L"SOFTWARE\\WXE account test");
    return found;
}
static volatile unsigned holder;
static unsigned hold(void) {
    if (RpcImpersonateClient(0)) return 0;
    holder = GetCurrentThreadId();
    Sleep(30000);
    holder = 0;
    return !RpcRevertToSelf();
}
static void __stdcall dispatch(RPC_MESSAGE *m) {
    unsigned what = *(unsigned *)m->Buffer;
    if (I_RpcGetBuffer(m)) return;
    *(unsigned *)m->Buffer = what == ASK ? serve() : what == HOLD ? hold() : what == WHICH ? holder : what == WHOSE ? GetCurrentProcessId() : 0;
    if (what == STOP) SetEvent(finished);
}
static RPC_DISPATCH_FUNCTION functions[] = {dispatch};
static RPC_DISPATCH_TABLE table = {1, functions, 0};
static RPC_SERVER_INTERFACE spec = {
    sizeof(RPC_SERVER_INTERFACE),
    {{0x61, 0x0d, 0x1a, 0x57, 0x0c, 0x3e, 0x4b, 0x4f, 0x9c, 0x10, 0x2b, 0x5d, 0x61, 0x77, 0x08, 0xa1}, 1, 0},
    {{0x04, 0x5d, 0x88, 0x8a, 0xeb, 0x1c, 0xc9, 0x11, 0x9f, 0xe8, 0x08, 0x00, 0x2b, 0x10, 0x48, 0x60}, 2, 0},
    &table, 0, 0, 0, 0, 0};

static unsigned endpoint(const W *name, const W *list) {
    void *descriptor = 0;
    if (list && !ConvertStringSecurityDescriptorToSecurityDescriptorW(list, 1, &descriptor, 0)) return 1;
    return RpcServerUseProtseqEpW(L"ncalrpc", 4, name, descriptor);
}
static unsigned server(void) {
    finished = CreateEventW(0, 1, 0, 0);
    if (endpoint(L"WXE_account_all", L"D:(A;;GRGWGX;;;WD)") || endpoint(L"WXE_account_system", L"D:(A;;GA;;;SY)") ||
        endpoint(L"WXE_account_none", 0))
        return 1;
    if (RpcServerRegisterIf(&spec, 0, 0) || RpcServerListen(1, 4, 1)) return 2;
    WaitForSingleObject(finished, 180000);
    Sleep(200); // for the last reply
    RpcMgmtStopServerListening(0);
    return RpcMgmtWaitServerListen() ? 3 : 0;
}
static unsigned ask(const W *where, const W *principal, unsigned what, unsigned *answer) {
    uintptr_t binding;
    if (RpcBindingFromStringBindingW(where, &binding)) return 1;
    unsigned status = principal ? RpcBindingSetAuthInfoW(binding, principal, PRIVACY, WINNT, 0, 0) : 0;
    if (!status) {
        RPC_MESSAGE m = {0};
        m.Handle = binding;
        m.BufferLength = 4;
        m.RpcInterfaceInformation = &spec;
        m.DataRepresentation = 0x10;
        if (!(status = I_RpcGetBuffer(&m))) {
            *(unsigned *)m.Buffer = what;
            if (!(status = I_RpcSendReceive(&m))) *answer = *(unsigned *)m.Buffer;
            I_RpcFreeBuffer(&m);
        }
    }
    RpcBindingFree(&binding);
    return status;
}
// Entries below the classes of the user: registered as version 4.2, neutral English.
static unsigned libraries(void) {
    static const unsigned made_up[4] = {0x57aa0001, 0x4c4c1234, 0x11223344, 0x55667788},
        stdole[4] = {0x20430, 0, 0xc0, 0x46000000};
    static const W root[] = L"Software\\Classes\\TypeLib\\{57AA0001-1234-4C4C-4433-221188776655}",
                   leaf[] = L"Software\\Classes\\TypeLib\\{57AA0001-1234-4C4C-4433-221188776655}\\4.2\\9\\win64",
                   file[] = L"C:\\test.tlb", standard[] = L"C:\\Windows\\System32\\stdole2.tlb";
    uintptr_t key;
    W *path = 0;
    void *library;
    if (RegCreateKeyExW(HKCU, leaf, 0, 0, 0, 0x20006, 0, &key, 0)) return 20;
    RegSetValueExW(key, 0, 0, 1, file, sizeof file);
    RegCloseKey(key);
    if (QueryPathOfRegTypeLib(made_up, 4, 0, 0x409, &path) || !same(path, file)) return 21;
    if (!QueryPathOfRegTypeLib(made_up, 4, 3, 0x409, &path) || !QueryPathOfRegTypeLib(made_up, 3, 0, 0x409, &path)) return 22;
    RegDeleteTreeW(HKCU, root);
    if (LoadTypeLibEx(standard, 2, &library)) return 23;
    if (RegisterTypeLibForUser(library, standard, 0)) return 24;
    if (QueryPathOfRegTypeLib(stdole, 2, 0, 0, &path)) return 25;
    if (UnRegisterTypeLibForUser(stdole, 2, 0, 0, 3)) return 26;
    return 0;
}
static unsigned single(unsigned what) {
    unsigned got = 0;
    return ask(L"ncalrpc:[WXE_account_all]", L"NT AUTHORITY\\SYSTEM", what, &got) ? 0 : got;
}
// Each right alone: end, suspend, read or set the context, write memory. The
// last one is MAXIMUM_ALLOWED, which is nothing here.
static unsigned opens(void) {
    static const unsigned thread[] = {1, 2, 8, 16, 0x1fffff}, process[] = {1, 8, 16, 32, 0x400, 0x800, 0x1fffff, 0x2000000};
    const unsigned tid = single(WHICH), pid = single(WHOSE);
    if (!tid || !pid) return 30;
    for (unsigned i = 0; i < sizeof thread / sizeof *thread; ++i)
        if (OpenThread(thread[i], 0, tid) || GetLastError() != 5) return 40 + i;
    for (unsigned i = 0; i < sizeof process / sizeof *process; ++i)
        if (OpenProcess(process[i], 0, pid) || GetLastError() != 5) return 50 + i;
    return OpenProcess(0x1fffff, 0, GetCurrentProcessId()) ? 0 : 60;
}
static unsigned client(void) {
    unsigned got = 0;
    if (writes()) return 10; // This must be an ordinary account.
    if (ask(L"ncalrpc:[WXE_account_all]", L"NT AUTHORITY\\SYSTEM", ASK, &got)) return 11;
    if (got != ALL) return 100 + got;
    if (ask(L"ncalrpc:[WXE_account_system]", L"NT AUTHORITY\\SYSTEM", ASK, &got) != 5) return 12;
    if (ask(L"ncalrpc:[WXE_account_none]", L"NT AUTHORITY\\SYSTEM", ASK, &got) != 1722) return 13;
    if (CreateDirectoryW(L"C:\\Windows", 0) || GetLastError() != 183) return 14;
    unsigned error = libraries();
    if (error) return error;
    return ask(L"ncalrpc:[WXE_account_all]", 0, STOP, &got) ? 15 : 0;
}
void start(void) {
    const W *s = GetCommandLineW();
    unsigned n = 0;
    while (s[n]) ++n;
    if (n > 5 && same(s + n - 5, L"holds")) ExitProcess(single(HOLD));
    if (n > 5 && same(s + n - 5, L"opens")) ExitProcess(opens());
    if (n > 5 && same(s + n - 5, L"which")) ExitProcess(single(WHICH));
    ExitProcess(n > 5 && same(s + n - 5, L"serve") ? server() : client());
}
