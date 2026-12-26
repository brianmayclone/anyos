// SPDX-License-Identifier: MIT
// Those who wait for a local call hear of it at once: a server without work of
// a new call, a caller of the end of the server in the middle of the call, and
// RpcMgmtWaitServerListen of the end of the listener. Each of them would also
// look again after 100 ms. The middle one of several times shows the difference.
#include "../../libs/libwxecore/win32/rpc.h"
#define API(type) __declspec(dllimport) type __stdcall
typedef unsigned U;
typedef uint16_t W;
API(U) RpcServerUseProtseqEpW(const W *, U, const W *, const void *);
API(U) RpcServerRegisterIf2(RPC_SERVER_INTERFACE *, const void *, void *, U, U, U, void *);
API(U) RpcServerListen(U, U, int);
API(U) RpcMgmtStopServerListening(uintptr_t);
API(U) RpcMgmtWaitServerListen(void);
API(U) RpcMgmtIsServerListening(uintptr_t);
API(U) RpcBindingFromStringBindingW(const W *, uintptr_t *);
API(U) RpcBindingFree(uintptr_t *);
API(U) I_RpcSendReceive(RPC_MESSAGE *);
API(void) Sleep(U);
API(void) ExitProcess(U);
API(U) GetCurrentProcessId(void);
API(W *) GetCommandLineW(void);
API(U) GetModuleFileNameW(uintptr_t, W *, U);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API(uintptr_t) CreateThread(void *, size_t, U(__stdcall *)(void *), void *, U, U *);
API(U) WaitForSingleObject(uintptr_t, U);
API(int) CloseHandle(uintptr_t);
API(int) QueryPerformanceCounter(uint64_t *);
API(int) QueryPerformanceFrequency(uint64_t *);
API(uintptr_t) GetStdHandle(U);
API(int) WriteFile(uintptr_t, const void *, U, U *, void *);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
enum { ROUNDS = 9, CALLS = 5, END = 77, LIMIT = 20, FAILED = 1726 };

static uintptr_t binding;
static void __stdcall dispatch(RPC_MESSAGE *);
static RPC_DISPATCH_FUNCTION functions[] = {dispatch};
static RPC_DISPATCH_TABLE table = {1, functions, 0};
static RPC_SERVER_INTERFACE spec = {
    sizeof spec,
    {{0x1b, 0x70, 0x2e, 0x5c, 0x91, 0x04, 0x4d, 0x4e, 0x8a, 0x35, 0x0f, 0x66, 0xd2, 0x7a, 0x19, 0xc8}, 1, 0},
    {{4, 0x5d, 0x88, 0x8a, 0xeb, 0x1c, 0xc9, 0x11, 0x9f, 0xe8, 8, 0, 0x2b, 0x10, 0x48, 0x60}, 2, 0},
    &table, 0, 0, 0, 0, 0};
static void __stdcall dispatch(RPC_MESSAGE *m) {
    U arg = *(U *)m->Buffer;
    if (arg == END) {
        Sleep(60);
        ExitProcess(0);
    }
    if (!I_RpcGetBuffer(m)) *(U *)m->Buffer = arg + 1;
}
static U exchange(U arg) {
    RPC_MESSAGE m = {0};
    m.Handle = binding, m.BufferLength = 4, m.RpcInterfaceInformation = &spec, m.DataRepresentation = 0x10;
    CHECK(!I_RpcGetBuffer(&m));
    *(U *)m.Buffer = arg;
    U status = I_RpcSendReceive(&m);
    CHECK(status || (m.BufferLength == 4 && *(U *)m.Buffer == arg + 1));
    I_RpcFreeBuffer(&m);
    return status;
}

static uint64_t now(void) {
    uint64_t t;
    QueryPerformanceCounter(&t);
    return t;
}
static U ms(uint64_t from, uint64_t to) {
    uint64_t rate;
    QueryPerformanceFrequency(&rate);
    return to > from ? (U)(to - from) / ((U)rate / 1000) : 0; // far below 2^32
}
static uint64_t ended;
static U __stdcall watch(void *process) {
    WaitForSingleObject((uintptr_t)process, ~0u);
    ended = now();
    return 0;
}
static U middle(const char *what, U *times, U n) {
    char line[160];
    U at = 0;
    for (U i = 1; i < n; ++i)
        for (U k = i; k && times[k] < times[k - 1]; --k) {
            U t = times[k];
            times[k] = times[k - 1], times[k - 1] = t;
        }
    while (what[at]) line[at] = what[at], ++at;
    U shown[3] = {times[n / 2], times[0], times[n - 1]};
    for (U i = 0; i < 3; ++i) {
        U digits = 1;
        for (U v = shown[i]; v >= 10; v /= 10) ++digits;
        for (U d = digits, v = shown[i]; d; --d, v /= 10) line[at + d - 1] = (char)('0' + v % 10);
        at += digits;
        line[at++] = i == 0 ? ' ' : i == 1 ? '-' : '\r';
    }
    line[at++] = '\n';
    WriteFile(GetStdHandle((U)-11), line, at, &at, 0);
    return times[n / 2];
}
static W endpoint[] = L"WXE_wake_00000000_0", address[] = L"ncalrpc:[WXE_wake_00000000_0]";
static void name(U id, U round) {
    for (U i = 0; i < 8; ++i) {
        W c = L"0123456789abcdef"[id >> (28 - 4 * i) & 15];
        endpoint[9 + i] = c, address[18 + i] = c;
    }
    endpoint[18] = address[27] = (W)('a' + round);
}
static void serve(void) {
    CHECK(!RpcServerUseProtseqEpW(L"ncalrpc", 2, endpoint, 0));
    CHECK(!RpcServerRegisterIf2(&spec, 0, 0, 0, 2, 64, 0));
    CHECK(!RpcServerListen(1, 2, 1));
}
static void connect(void) {
    U tries = 0;
    CHECK(!RpcBindingFromStringBindingW(address, &binding));
    while (RpcMgmtIsServerListening(binding)) {
        CHECK(++tries < 1500);
        Sleep(20);
    }
}

void mainCRTStartup(void) {
    static W program[300], line[400];
    static U idle[ROUNDS * CALLS], end[ROUNDS], stop[ROUNDS];
    W *given = GetCommandLineW();
    U n = 0;
    while (given[n]) ++n;
    if (n > 11 && given[n - 11] == '#') { // #(id)-(round)
        U id = 0;
        for (U i = n - 10; i < n - 2; ++i) id = id << 4 | (given[i] <= '9' ? given[i] - '0' : given[i] - 'a' + 10);
        name(id, given[n - 1] - 'a');
        serve();
        Sleep(60000);
        ExitProcess(1);
    }
    CHECK(GetModuleFileNameW(0, program, 300));
    for (U round = 0; round < ROUNDS; ++round) {
        U at = 0;
        name(GetCurrentProcessId(), round);
        line[at++] = '"';
        for (U i = 0; program[i]; ++i) line[at++] = program[i];
        line[at++] = '"', line[at++] = ' ', line[at++] = '#';
        for (U i = 0; i < 8; ++i) line[at++] = endpoint[9 + i];
        line[at++] = '-', line[at++] = (W)('a' + round), line[at] = 0;
        static U startup[26];
        startup[0] = sizeof(void *) == 8 ? 104 : 68;
        struct { uintptr_t process, thread; U pid, tid; } child;
        CHECK(CreateProcessW(program, line, 0, 0, 0, 0, 0, 0, startup, &child));
        connect();
        for (U i = 0; i < CALLS; ++i) {
            Sleep(37); // The receivers are asleep again.
            uint64_t start = now();
            CHECK(!exchange(i));
            idle[round * CALLS + i] = ms(start, now());
        }
        uintptr_t thread = CreateThread(0, 0, watch, (void *)child.process, 0, 0);
        CHECK(thread);
        CHECK(exchange(END) == FAILED);
        uint64_t back = now();
        CHECK(!WaitForSingleObject(thread, 20000));
        end[round] = ms(ended, back);
        CHECK(!RpcBindingFree(&binding));
        CloseHandle(thread), CloseHandle(child.thread), CloseHandle(child.process);
    }
    name(GetCurrentProcessId(), ROUNDS);
    serve();
    for (U round = 0; round < ROUNDS; ++round) {
        Sleep(37);
        uint64_t start = now();
        CHECK(!RpcMgmtStopServerListening(0) && !RpcMgmtWaitServerListen());
        stop[round] = ms(start, now());
        CHECK(!RpcServerListen(1, 2, 1));
    }
    U a = middle("call of a server without work, ms: ", idle, ROUNDS * CALLS);
    U b = middle("end of the server during a call, ms: ", end, ROUNDS);
    U c = middle("end of the listener, ms: ", stop, ROUNDS);
    ExitProcess((a >= LIMIT) + 2 * (b >= LIMIT) + 4 * (c >= LIMIT));
}
