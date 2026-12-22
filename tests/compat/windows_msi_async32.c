// SPDX-License-Identifier: MIT
// One PE32 DLL instance must serve both the detached server and its client.
#include <stdint.h>
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall

#ifdef ACTION_DLL
API unsigned MsiGetPropertyW(unsigned, const W *, W *, unsigned *);
API unsigned MsiSetPropertyW(unsigned, const W *, const W *);
API unsigned GetCurrentThreadId(void);
API unsigned GetTickCount(void);
API void Sleep(unsigned);
API void OutputDebugStringA(const char *);

enum { READY = 1, ACK, DONE, FAILED, CANCELLING, CANCELLED };
static unsigned phase, server_tid, server_handle, client_handle;

static unsigned fail(const char *msg) {
    OutputDebugStringA(msg);
    __atomic_store_n(&phase, FAILED, __ATOMIC_RELEASE);
    return 1603;
}

static int wait_for(unsigned wanted) {
    unsigned start = GetTickCount();
    do {
        unsigned value = __atomic_load_n(&phase, __ATOMIC_ACQUIRE);
        if (value == wanted) return 1;
        if (value == FAILED) return 0;
        Sleep(1);
    } while (GetTickCount() - start < 5000);
    return 0;
}

static int flag(unsigned session, W expected) {
    W value[2];
    unsigned n = 2;
    return !MsiGetPropertyW(session, L"PUBLIC_FLAG", value, &n) &&
           n == 1 && value[0] == expected && !value[1];
}

unsigned __stdcall Server(unsigned session) {
    if (!flag(session, '1') || MsiSetPropertyW(session, L"PUBLIC_FLAG", L"S"))
        return fail("async32: initial server property failed\n");
    server_tid = GetCurrentThreadId();
    server_handle = session;
    __atomic_store_n(&phase, READY, __ATOMIC_RELEASE);
    if (!wait_for(ACK) || !flag(session, 'C'))
        return fail("async32: client property not visible to server\n");
    __atomic_store_n(&phase, DONE, __ATOMIC_RELEASE);
    return 1603; // Type 193 must ignore this return value.
}

unsigned __stdcall Client(unsigned session) {
    if (!wait_for(READY) || !server_tid || server_tid == GetCurrentThreadId() ||
        session == server_handle || !flag(session, 'S') ||
        MsiSetPropertyW(session, L"PUBLIC_FLAG", L"C"))
        return fail("async32: client handshake failed\n");
    client_handle = session;
    __atomic_store_n(&phase, ACK, __ATOMIC_RELEASE);
    return 0;
}

unsigned __stdcall Finish(unsigned session) {
    if (!wait_for(DONE) || session != client_handle || !flag(session, 'C'))
        return fail("async32: FirstSequence order or property mismatch\n");
    // FLS cleanup invalidates the server handle while the client stays live.
    unsigned start = GetTickCount();
    do {
        W value[2];
        unsigned n = 2;
        if (MsiGetPropertyW(server_handle, L"PUBLIC_FLAG", value, &n) == 6) {
            if (MsiSetPropertyW(session, L"PUBLIC_FLAG", L"X"))
                return fail("async32: cancel property failed\n");
            __atomic_store_n(&phase, CANCELLING, __ATOMIC_RELEASE);
            OutputDebugStringA("async32: handshake and cleanup passed\n");
            return 1602; // Cancel before any payload is installed.
        }
        Sleep(1);
    } while (GetTickCount() - start < 5000);
    return fail("async32: server handle still live\n");
}

unsigned __stdcall Cancel(unsigned session) {
    if (__atomic_exchange_n(&phase, CANCELLED, __ATOMIC_ACQ_REL) != CANCELLING ||
        session != client_handle || !flag(session, 'X'))
        return fail("async32: cancel action order, session or property mismatch\n");
    OutputDebugStringA("async32: cancel action passed\n");
    return 0;
}

unsigned __stdcall UnexpectedSuccess(unsigned session) {
    (void)session;
    return fail("async32: unexpected success action\n");
}

unsigned __stdcall UnexpectedFailure(unsigned session) {
    (void)session;
    return fail("async32: unexpected failure action\n");
}

unsigned __stdcall UnexpectedSuspend(unsigned session) {
    (void)session;
    return fail("async32: unexpected suspend action\n");
}
#else
API unsigned MsiInstallProductW(const W *, const W *);
API unsigned LoadLibraryA(const char *);
API void *GetProcAddress(unsigned, const char *);
API int FreeLibrary(unsigned);
API __declspec(noreturn) void ExitProcess(unsigned);
void mainCRTStartup(void) {
    unsigned dll = LoadLibraryA("msi.dll");
    if (!dll) ExitProcess(10);
    void *named = GetProcAddress(dll, "MsiInstallProductW");
    void *ordinal = GetProcAddress(dll, (const char *)88);
    if (!FreeLibrary(dll)) ExitProcess(11);
    if (!named || named != (void *)MsiInstallProductW) ExitProcess(12);
    if (ordinal != named) ExitProcess(13);
    unsigned status = MsiInstallProductW(L"C:\\game\\async.msi", L"PUBLIC_FLAG=1");
    ExitProcess(status == 1602 ? 0 : status ? status : 1);
}
#endif
