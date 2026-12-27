// SPDX-License-Identifier: MIT
// Messages between programs of 32 and 64 bits in every direction. Needs
// NAME32.exe and NAME64.exe beside each other, and starts both as a partner.
// Exit code 0, the line that failed, or 10000 more with the 64-bit partner.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t H;
typedef intptr_t L;
typedef uint32_t U;
typedef wchar_t W;
API(__declspec(noreturn) void) ExitProcess(U);
API(const W *) GetCommandLineW(void);
API(U) GetModuleFileNameW(H, W *, U);
API(H) GetModuleHandleW(const W *);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API(U) WaitForSingleObject(H, U);
API(int) GetExitCodeProcess(H, U *);
API(int) TerminateProcess(H, U);
API(int) CloseHandle(H);
API(U) GetCurrentProcessId(void);
API(U) GetLastError(void);
API(void) SetLastError(U);
API(U) GetTickCount(void);
API(void) Sleep(U);
typedef struct { H h; U msg; H w; L l; U time; int x, y; } Msg;
API(U) RegisterClassW(const void *);
API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API(L) DefWindowProcW(H, U, H, L);
API(int) DestroyWindow(H);
API(int) IsWindow(H);
API(U) GetWindowThreadProcessId(H, U *);
API(int) PeekMessageW(Msg *, H, U, U, U);
API(int) GetMessageW(Msg *, H, U, U);
API(L) DispatchMessageW(const Msg *);
API(L) SendMessageW(H, U, H, L);
API(L) SendMessageA(H, U, H, L);
API(int) PostMessageW(H, U, H, L);
API(int) SendNotifyMessageW(H, U, H, L);
API(L) SendMessageTimeoutW(H, U, H, L, U, U, H *);
API(int) InSendMessage(void);
API(U) MsgWaitForMultipleObjects(U, const H *, int, U, U);
enum { APP = 0x8000, HELLO = APP, ADD, STATE, CALL_BACK, STUCK, TANGLE, LEAVE, SIGNED };
static int partner;
#define FAIL(n) do { if (process[0]) TerminateProcess(process[0], 1); ExitProcess((U)(n) + 10000 * partner); } while (0)
#define CHECK(x) do { if (!(x)) FAIL(__LINE__); } while (0)
static H process[2], me, other;
static U posted, notified, added, inside;
typedef struct { H tag; U bytes; const void *data; } Copy;
static L __stdcall proc(H h, U m, H w, L l) {
    switch (m) {
    case HELLO: other = w; return 1;
    case ADD: inside = (U)InSendMessage(); return ++added, (L)w + l;
    case STATE: return (L)(w == 0 ? posted : w == 1 ? notified : inside);
    case CALL_BACK: return w > 40 ? 0 : 1 + SendMessageW(other, CALL_BACK, w + 1, 0);
    case STUCK: Sleep((U)w); return 5;
    case TANGLE: return SendMessageW(other, ADD, w, 1);
    case SIGNED: return l == -5 && w == 0xfffffff0u ? -7 : 1;
    case LEAVE: ExitProcess(77);
    case APP + 20: posted = posted * 10 + (U)w; return 0;
    case APP + 21: ++notified; return 0;
    case 0x4a: {
        const Copy *c = (const Copy *)l;
        U sum = (U)c->tag;
        for (U i = 0; i < c->bytes; ++i) sum += ((const uint8_t *)c->data)[i];
        return (L)sum;
    }
    }
    return DefWindowProcW(h, m, w, l);
}
static void create(const W *name) {
    const struct { U style; void *proc; int a, b; H module, icon, cursor, brush; const W *menu, *name; }
        kind = {.proc = proc, .module = GetModuleHandleW(0), .name = name};
    RegisterClassW(&kind);
    me = CreateWindowExW(0, name, L"first", 0x80000000, 40, 50, 300, 200, 0, 0, kind.module, 0);
}
static void child(H parent) {
    Msg m;
    create(L"PairChild");
    other = parent;
    if (!me || SendMessageW(parent, HELLO, me, 0) != 1) ExitProcess(200);
    while (GetMessageW(&m, 0, 0, 0) > 0) DispatchMessageW(&m);
    ExitProcess(201);
}
static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static uint8_t big[200000];
static void run(const W *path) {
    static struct { U size; void *a, *b, *c; U d[8]; uint16_t e, f; void *g, *h, *i, *j; } start;
    struct { H process, thread; U pid, tid; } p;
    W line[24] = L"x #00000000";
    for (int i = 0; i < 8; ++i) line[3 + i] = L"0123456789abcdef"[(U)me >> (28 - 4 * i) & 15];
    start.size = sizeof start;
    other = 0, process[0] = 0;
    CHECK(CreateProcessW(path, line, 0, 0, 0, 0, 0, 0, &start, &p));
    process[0] = p.process;
    Msg m;
    for (U begin = GetTickCount(); !other;) {
        CHECK(GetTickCount() - begin < 20000 && WaitForSingleObject(p.process, 0) == 258);
        MsgWaitForMultipleObjects(1, process, 0, 1000, 0x4ff);
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
    }
    const H h = other;
    U pid = 0, code = 0;
    CHECK(IsWindow(h) && !IsWindow(h + 100000));
    CHECK(GetWindowThreadProcessId(h, &pid) == p.tid && pid == p.pid && pid != GetCurrentProcessId());
    CHECK(SendMessageW(h, ADD, 40, 2) == 42 && SendMessageA(h, ADD, 1, 2) == 3);
    CHECK(SendMessageW(h, STATE, 2, 0) == 1); // InSendMessage
    CHECK(SendMessageW(h, SIGNED, 0xfffffff0u, -5) == -7);
    for (int i = 1; i < 5; ++i) CHECK(PostMessageW(h, APP + 20, (H)i, 0));
    CHECK(SendNotifyMessageW(h, APP + 21, 0, 0));
    for (int i = 0; i < 100 && SendMessageW(h, STATE, 0, 0) != 1234; ++i) Sleep(20);
    CHECK(SendMessageW(h, STATE, 0, 0) == 1234 && SendMessageW(h, STATE, 1, 0) == 1);
    // Both send to each other inside of a call.
    CHECK(SendMessageW(h, CALL_BACK, 0, 0) == 41);
    CHECK(SendMessageW(h, TANGLE, 8, 0) == 9 && added);
    // Only messages with a defined copy carry a buffer.
    U sum = 9;
    for (U i = 0; i < sizeof big; ++i) sum += big[i] = (uint8_t)(i * 7);
    const Copy copy = {9, sizeof big, big}, none = {33, 0, 0};
    CHECK((U)SendMessageW(h, 0x4a, me, (L)&copy) == sum && SendMessageW(h, 0x4a, me, (L)&none) == 33);
    CHECK(!PostMessageW(h, 0x4a, me, (L)&copy) && GetLastError() == 1159);
    CHECK(!SendMessageW(h, 0x4e, 0, (L)&copy) && GetLastError() == 50); // WM_NOTIFY
    W text[32] = L"";
    char narrow[32] = "";
    CHECK(SendMessageW(h, 0x0c, 0, (L)L"Größe") && SendMessageW(h, 0x0e, 0, 0) == 5);
    CHECK(SendMessageW(h, 0x0d, 32, (L)text) == 5 && same(text, L"Größe"));
    CHECK(SendMessageW(h, 0x0d, 3, (L)text) == 2 && same(text, L"Gr"));
    CHECK(SendMessageA(h, 0x0c, 0, (L)"plain"));
    const L length = SendMessageA(h, 0x0d, 32, (L)narrow);
    CHECK(length == 5);
    CHECK(narrow[0] == 'p' && narrow[4] == 'n' && !narrow[5]);
    // A receiver that does not answer: SMTO_ABORTIFHUNG with a limit.
    H result = 1;
    U begin = GetTickCount();
    CHECK(!SendMessageTimeoutW(h, STUCK, 1500, 0, 2, 200, &result) && GetLastError() == 1460);
    CHECK(GetTickCount() - begin < 1300);
    CHECK(SendMessageTimeoutW(h, ADD, 2, 4, 0, 10000, &result) && result == 6);
    CHECK(!SendMessageTimeoutW(h + 100000, ADD, 2, 4, 0, 100, &result) && !SendNotifyMessageW(h + 100000, ADD, 0, 0));
    CHECK(!DestroyWindow(h) && IsWindow(h));
    // The partner ends inside of a call.
    CHECK(!SendMessageW(h, LEAVE, 0, 0));
    CHECK(!WaitForSingleObject(p.process, 5000) && GetExitCodeProcess(p.process, &code) && code == 77);
    CHECK(!IsWindow(h) && !PostMessageW(h, APP, 0, 0) && GetLastError() == 1400);
    CloseHandle(p.process), CloseHandle(p.thread);
    process[0] = 0;
}
void mainCRTStartup(void) {
    const W *c = GetCommandLineW();
    while (*c && *c != '#') ++c;
    if (*c) {
        U h = 0;
        while (*++c) h = h << 4 | (*c <= '9' ? *c - '0' : *c - 'a' + 10);
        child(h);
    }
    static W path[300];
    const U n = GetModuleFileNameW(0, path, 300);
    create(L"PairParent");
    CHECK(me && n > 6);
    for (partner = 0; partner < 2; ++partner) {
        path[n - 6] = partner ? '6' : '3', path[n - 5] = partner ? '4' : '2';
        run(path);
    }
    partner = 0;
    ExitProcess(0);
}
