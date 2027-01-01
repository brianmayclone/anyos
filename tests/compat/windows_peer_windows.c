// SPDX-License-Identifier: MIT
// A window of another process: queries, posted and sent messages, copied
// buffers, nested calls, time limits and the end of the owner. "@PROGRAM" as
// argument takes the other side from the build of another width.
typedef unsigned short W;
typedef unsigned u32;
#ifdef _WIN64
#define I __declspec(dllimport)
#define CALL
typedef unsigned long long P;
#else
#define CALL __stdcall
#define I __declspec(dllimport)
typedef unsigned P;
#define GetWindowLongPtrW GetWindowLongW
#define SetWindowLongPtrW SetWindowLongW
#endif
I void CALL ExitProcess(u32);
I W *CALL GetCommandLineW(void);
I u32 CALL GetModuleFileNameW(void *, W *, u32);
I int CALL CreateProcessW(const W *, W *, void *, void *, int, u32, void *, const W *, void *, void *);
I u32 CALL WaitForSingleObject(P, u32);
I int CALL GetExitCodeProcess(P, u32 *);
I int CALL GetExitCodeThread(P, u32 *);
I int CALL CloseHandle(P);
I u32 CALL GetCurrentProcessId(void);
I u32 CALL GetCurrentThreadId(void);
I u32 CALL GetLastError(void);
I void CALL SetLastError(u32);
I void CALL Sleep(u32);
typedef struct { u32 size, style; void *proc; int cls, wnd; P instance, icon, cursor, brush; const W *menu, *name; P small; } Class;
typedef struct { P h; u32 msg; P w, l; u32 time; int x, y; } Msg;
I unsigned short CALL RegisterClassExW(const Class *);
I P CALL CreateWindowExW(u32, const W *, const W *, u32, int, int, int, int, P, P, P, void *);
I P CALL DefWindowProcW(P, u32, P, P);
I int CALL PeekMessageW(Msg *, P, u32, u32, u32);
I int CALL GetMessageW(Msg *, P, u32, u32);
I P CALL DispatchMessageW(const Msg *);
I int CALL DestroyWindow(P);
I int CALL IsWindow(P);
I int CALL IsWindowVisible(P);
I u32 CALL GetWindowThreadProcessId(P, u32 *);
I int CALL GetClassNameW(P, W *, int);
I int CALL GetWindowRect(P, int *);
I int CALL GetClientRect(P, int *);
I int CALL ClientToScreen(P, int *);
I P CALL GetAncestor(P, u32);
I P CALL GetWindowLongPtrW(P, int);
I P CALL SetWindowLongPtrW(P, int, P);
I int CALL PostMessageW(P, u32, P, P);
I P CALL SendMessageW(P, u32, P, P);
I int CALL SendNotifyMessageW(P, u32, P, P);
I P CALL SendMessageTimeoutW(P, u32, P, P, u32, u32, P *);
I int CALL InSendMessage(void);
I int CALL ReplyMessage(P);
I u32 CALL GetTickCount(void);
I void CALL ExitThread(u32);
I P CALL GetParent(P);
I int CALL GetKeyboardState(unsigned char *);
I int CALL SetKeyboardState(const unsigned char *);
I short CALL GetKeyState(int);
I P CALL SetParent(P, P);
I int CALL SetWindowPos(P, P, int, int, int, int, u32);
I int CALL ShowWindow(P, int);
I P CALL CreateThread(void *, P, u32 (CALL *)(void *), void *, u32, u32 *);
I P CALL BeginPaint(P, void *);
I P CALL CreateSolidBrush(u32);
I int CALL DeleteObject(P);
I int CALL FillRect(P, const int *, P);
I int CALL InvalidateRect(P, const int *, int);
I int CALL EndPaint(P, const void *);
enum { APP = 0x8000 };
#define CHECK(x) do { ++step; if (!(x)) ExitProcess(step); } while (0)
typedef struct { P tag; u32 bytes; const void *data; } Copy;

static P peer;       // window of the other side
static u32 posted, notified, nested;
static P job, extra; // a thread of the other side and its window
static P CALL proc(P, u32, P, P);
static P open(const W *, const W *, u32, P);
static P hidden(P);
// Sends to the main thread, which calls another process meanwhile.
static P target[2];
static u32 CALL asker(void *unused) {
    (void)unused;
    return (u32)SendMessageW(target[0], APP + 12, target[1], 0);
}
static u32 CALL leaver(void *unused) {
    Msg m;
    (void)unused;
    extra = open(L"PeerExtra", L"", 0x80000000, 0);
    while (GetMessageW(&m, 0, 0, 0) > 0) DispatchMessageW(&m);
    return 0;
}
// A new thread handles no message, whatever the one before it did.
static u32 CALL newcomer(void *unused) {
    Msg m;
    (void)unused;
    PeekMessageW(&m, 0, 0, 0, 0);
    return 40 + InSendMessage() + 2 * ReplyMessage(5);
}
static P CALL proc(P h, u32 m, P w, P l) {
    switch (m) {
    case 15: {
        P paint[72 / sizeof(P)], brush = CreateSolidBrush((u32)GetWindowLongPtrW(h, -21));
        int area[4];
        BeginPaint(h, paint);
        GetClientRect(h, area);
        FillRect(paint[0], area, brush);
        DeleteObject(brush);
        return !EndPaint(h, paint);
    }
    case APP: posted = (u32)(w + l); return 0;
    case APP + 1: return InSendMessage() ? w * 3 + l : 0;
    case APP + 2: return SendMessageW((P)w, APP + 3, 5, 0) + 1;   // call back into the caller
    case APP + 3: ++nested; return w * 10;
    case APP + 4: Sleep(1500); return 1;
    case APP + 5: ++notified; return 0;
    case APP + 11: // The caller goes on with this answer, not with the later one.
        notified = 0;
        if (ReplyMessage(w + 1) && !ReplyMessage(w + 2)) Sleep(1500), notified = 9;
        return 0;
    case APP + 12: SendMessageW(w, APP + 13, h, 0); return 5;
    case APP + 13: return SendMessageW(w, APP + 11, 100, 0);
    case APP + 14:
        target[0] = h, target[1] = w;
        job = CreateThread(0, 0, l == 0 ? asker : l == 1 ? leaver : newcomer, 0, 0, 0);
        return job != 0;
    case APP + 15: {
        u32 code = 0;
        GetExitCodeThread(job, &code);
        return code; // 259 while it runs
    }
    case APP + 16: ExitThread(7);
    case APP + 17: return extra;
    case APP + 18: return hidden(w);
    case APP + 10: return SetParent(w, h);
    case APP + 6: return posted + (notified << 16);
    case APP + 8: return GetParent(h) == w && GetAncestor(h, 1) == (w ? w : 1);
    case APP + 9: return SetParent((P)w, h);
    case APP + 7: DestroyWindow(h); ExitProcess(77);
    case 0x4a: {
        const Copy *c = (const Copy *)l;
        u32 sum = (u32)c->tag;
        for (u32 i = 0; i < c->bytes; ++i) sum += ((const unsigned char *)c->data)[i];
        return sum;
    }
    }
    return DefWindowProcW(h, m, w, l);
}
static P open(const W *name, const W *title, u32 style, P parent) {
    Class c = {.size = sizeof c, .proc = proc, .name = name};
    RegisterClassExW(&c);
    return CreateWindowExW(0, name, title, style, 40, 50, 300, 200, parent, 0, 0, 0);
}
// A window without pixels, as Delphi programs make them for messages.
static P hidden(P parent) {
    return CreateWindowExW(0x80, L"PeerExtra", L"", 0x80000000, 0, 0, 0, 0, parent, 0, 0, 0);
}
static void pump(void) {
    Msg m;
    while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
}
static u32 outcome(void) {
    u32 code = 259;
    for (int i = 0; i < 1000 && code == 259; ++i, Sleep(10)) code = (u32)SendMessageW(peer, APP + 15, 0, 0);
    return code;
}
static P number(const W *s) {
    P v = 0;
    while (*s >= '0' && *s <= '9') v = v * 10 + *s++ - '0';
    return v;
}
static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static void child(P parent) {
    P h = open(L"PeerChild", L"child title", 0x80000000, 0);
    P inner = CreateWindowExW(0, L"PeerChild", L"", 0x50000000, 10, 20, 60, 40, h, 0, 0, 0);
    if (!h || !inner) ExitProcess(90);
    PostMessageW(parent, APP, h, 0);
    PostMessageW(parent, APP + 5, inner, 0);
    Msg m;
    while (GetMessageW(&m, 0, 0, 0) > 0) DispatchMessageW(&m);
    ExitProcess(91);
}
// "=" shows a window whose content belongs to a second process, which itself
// reaches beyond the area. For looking at, not for the automatic run.
static P colored(const W *name, u32 color, u32 style, int x, int y, int w, int height, P parent) {
    Class c = {.size = sizeof c, .proc = proc, .name = name};
    RegisterClassExW(&c);
    P h = CreateWindowExW(0, name, name, style, x, y, w, height, parent, 0, 0, 0);
    SetWindowLongPtrW(h, -21, color);
    InvalidateRect(h, 0, 1);
    return h;
}
static void loop(void) {
    Msg m;
    while (GetMessageW(&m, 0, 0, 0) > 0) DispatchMessageW(&m);
    ExitProcess(0);
}
static void embedded(P parent) {
    P h = colored(L"Inside", 0xd07020, 0x50000000, 60, 40, 900, 200, parent);
    if (!h || !colored(L"Nested", 0x30c0f0, 0x50000000, 20, 20, 100, 60, h)) ExitProcess(92);
    loop();
}
// ":" shows a child whose own top-level window stays hidden.
static void lent(P target) {
    P h = open(L"Hidden", L"hidden", 0x80000000, 0);
    P in = colored(L"Lent", 0x3090e0, 0x50000000, 50, 30, 260, 160, h);
    if (!h || !in) ExitProcess(94);
    colored(L"LentNested", 0x40d060, 0x50000000, 20, 20, 100, 60, in);
    PostMessageW(target, APP + 10, in, 0);
    loop();
}
static const W *other;
static u32 spawn(W mark, P window, void *out) {
    static W path[260], line[40], digits[20];
    static u32 startup[26] = {sizeof(void *) == 8 ? 104 : 68};
    int n = 0;
    W *q = line;
    if (!other && !GetModuleFileNameW(0, path, 260)) return 0;
    for (int i = 0; other && i < 259 && other[i]; ++i) path[i] = other[i];
    *q++ = 'p'; *q++ = ' '; *q++ = mark;
    for (P v = window; v; v /= 10) digits[n++] = (W)('0' + v % 10);
    while (n) *q++ = digits[--n];
    *q = 0;
    return CreateProcessW(path, line, 0, 0, 0, 0, 0, 0, startup, out);
}
static u32 CALL mover(void *h) {
    int r[4];
    return SetWindowPos((P)h, 0, 3, 4, 50, 60, 0x14) && GetClientRect((P)h, r) && r[2] == 50 && r[3] == 60;
}
void mainCRTStartup(void) {
    u32 step = 0, pid = 0, code = 0;
    struct { P process, thread; u32 pid, tid; } p;
    // Only the argument selects the probe. A drive prefix can contain ':'.
    W *a = GetCommandLineW();
    W end = *a == '"' ? *a++ : ' ';
    while (*a && *a != end) ++a;
    if (*a) ++a;
    while (*a == ' ') ++a;
    if (*a) {
        if (*a == '@') other = a + 1;
        if (*a == '#') child(number(a + 1));
        if (*a == '+') embedded(number(a + 1));
        if (*a == '-') lent(number(a + 1));
        if (*a == '=' || *a == ':') {
            P h = colored(L"Outside", 0xf0f0f0, 0x10cf0000, 200, 150, 500, 350, 0);
            if (!h || !spawn(*a == '=' ? '+' : '-', h, &p)) ExitProcess(93);
            loop();
        }
    }
    P me = open(L"PeerParent", L"parent", 0x80000000, 0);
    CHECK(me);
    CHECK(spawn('#', me, &p));
    Msg m;
    P inner = 0;
    for (int i = 0; i < 1000 && !(peer && inner); ++i) {
        while (PeekMessageW(&m, 0, 0, 0, 1)) {
            if (m.h == me && m.msg == APP) peer = m.w;
            else if (m.h == me && m.msg == APP + 5) inner = m.w;
            else DispatchMessageW(&m);
        }
        Sleep(10);
    }
    CHECK(peer && inner);                                                           // 3
    // Queries
    CHECK(IsWindow(peer) && IsWindow(inner) && !IsWindow(peer + 100000));
    CHECK(GetWindowThreadProcessId(peer, &pid) == p.tid && pid == p.pid && pid != GetCurrentProcessId());
    W name[64];
    CHECK(GetClassNameW(peer, name, 64) == 9 && same(name, L"PeerChild"));          // 6
    int r[4], c[4], pt[2] = {3, 4};
    CHECK(GetWindowRect(peer, r) && r[2] - r[0] == 300 && r[3] - r[1] == 200);
    CHECK(GetClientRect(peer, c) && c[2] == 300 && c[3] == 200);
    CHECK(ClientToScreen(peer, pt) && pt[0] == r[0] + 3 && pt[1] == r[1] + 4);      // 9
    CHECK(!IsWindowVisible(peer) && GetClientRect(inner, c) && c[2] == 60 && c[3] == 40);
    CHECK(GetAncestor(inner, 2) == peer && GetAncestor(inner, 1) == peer && GetAncestor(peer, 2) == peer);
    CHECK((GetWindowLongPtrW(peer, -16) & 0x80000000) && (GetWindowLongPtrW(inner, -16) & 0x40000000));// 12
    SetLastError(0);
    CHECK(!SetWindowLongPtrW(peer, -21, 5) && GetLastError() == 5);
    CHECK(!DestroyWindow(peer) && IsWindow(peer));
    // Messages
    CHECK(SendMessageW(peer, APP + 1, 7, 2) == 23);                                 // 15
    CHECK(SendMessageW(inner, APP + 1, 1, 1) == 4);
    CHECK(PostMessageW(peer, APP, 30, 4) && SendNotifyMessageW(peer, APP + 5, 0, 0));
    P state = 0;
    for (int i = 0; i < 100 && state != (34 | 1 << 16); ++i, Sleep(10)) state = SendMessageW(peer, APP + 6, 0, 0);
    CHECK(state == (34 | 1 << 16));                                                 // 18
    CHECK(SendMessageW(peer, APP + 2, me, 0) == 51 && nested == 1);
    static unsigned char bytes[100000];
    u32 sum = 9;
    for (u32 i = 0; i < sizeof bytes; ++i) sum += bytes[i] = (unsigned char)(i * 7);
    Copy copy = {9, sizeof bytes, bytes};
    CHECK((u32)SendMessageW(peer, 0x4a, me, (P)&copy) == sum);
    CHECK(!PostMessageW(peer, 0x4a, me, (P)&copy) && GetLastError() == 1159);       // 21
    CHECK(SendMessageW(peer, 0x0c, 0, (P)L"new title"));
    CHECK(SendMessageW(peer, 0x0d, 64, (P)name) == 9 && same(name, L"new title"));
    P result = 5;
    CHECK(!SendMessageTimeoutW(peer, APP + 4, 0, 0, 0, 200, &result) && GetLastError() == 1460);// 24
    CHECK(SendMessageTimeoutW(peer, APP + 1, 2, 0, 0, 5000, &result) && result == 6);
    // A child of the other side's window
    P in = CreateWindowExW(0, L"PeerParent", L"", 0x40000000, 10, 20, 60, 40, peer, 5, 0, 0);
    CHECK(in && GetParent(in) == peer && GetAncestor(in, 1) == peer && GetAncestor(in, 2) == peer && GetAncestor(in, 3) == peer);
    CHECK(GetWindowRect(peer, r) && GetWindowRect(in, c) && c[0] == r[0] + 10 && c[1] == r[1] + 20
        && c[2] - c[0] == 60 && c[3] - c[1] == 40);
    CHECK(SetWindowPos(in, 0, 5, 6, 80, 90, 0x14) && GetWindowRect(in, c) && c[0] == r[0] + 5
        && c[1] == r[1] + 6 && c[2] - c[0] == 80 && c[3] - c[1] == 90);
    CHECK(GetWindowThreadProcessId(in, &pid) == GetCurrentThreadId() && pid == GetCurrentProcessId());
    CHECK(DestroyWindow(in) && !IsWindow(in));                                      // 30
    CHECK(SetParent(me, peer) && GetParent(me) == peer && GetAncestor(me, 2) == peer && GetAncestor(me, 3) == peer);
    CHECK(GetWindowRect(me, c) && c[0] == r[0] + 40 && c[1] == r[1] + 50);
    CHECK(SetParent(me, 0) == peer && GetWindowRect(me, c) && c[0] == 40 && c[1] == 50);// 33
    SetLastError(0);
    CHECK(!SetParent(me, 0x3ffffff0) && GetLastError() == 1400);
    // The other side's window inside one of ours
    CHECK(SetParent(peer, me) == 1 && GetAncestor(peer, 1) == me);
    CHECK(SendMessageW(peer, APP + 8, me, 0) == 1);                                 // 36
    CHECK(GetWindowRect(peer, r) && GetWindowRect(me, c) && r[0] == c[0] + 40 && r[1] == c[1] + 50);
    CHECK(!SetParent(me, peer) && GetLastError() == 87);
    CHECK(SetParent(peer, 0) == me && SendMessageW(peer, APP + 8, 0, 0) == 1);      // 39
    // A child of the other side, while its own top-level window is hidden
    CHECK(SetParent(inner, me) == peer && GetAncestor(inner, 1) == me && GetAncestor(peer, 1) == 1);
    CHECK(SendMessageW(inner, APP + 8, me, 0) == 1 && GetAncestor(inner, 2) == me && GetAncestor(inner, 3) == me);
    CHECK(GetWindowRect(inner, r) && r[0] == c[0] + 10 && r[1] == c[1] + 20 && r[2] - r[0] == 60);
    CHECK(GetWindowRect(peer, r) && r[0] == 40 && r[1] == 50);                       // 43
    CHECK(SendMessageW(peer, APP + 9, inner, 0) == me && GetAncestor(inner, 1) == peer);
    CHECK(GetWindowRect(inner, c) && c[0] == r[0] + 10 && c[1] == r[1] + 20);
    CHECK(SetParent(inner, me) == peer && GetParent(inner) == me);                  // 46
    // Geometry and visibility of the other side's windows
    CHECK(SetWindowPos(inner, 0, 15, 25, 70, 45, 0x14) && GetWindowRect(inner, r) && GetWindowRect(me, c)
        && r[0] == c[0] + 15 && r[1] == c[1] + 25 && r[2] - r[0] == 70 && r[3] - r[1] == 45);
    CHECK(SetWindowPos(peer, 0, 60, 70, 320, 210, 0x14) && GetWindowRect(peer, r) && r[0] == 60 && r[1] == 70
        && r[2] == 380 && r[3] == 280);
    CHECK(!ShowWindow(peer, 4) && IsWindowVisible(peer) && ShowWindow(peer, 0) && !IsWindowVisible(peer));// 49
    // The same from another thread of this process
    P own = CreateWindowExW(0, L"PeerParent", L"", 0x40000000, 1, 2, 30, 40, me, 5, 0, 0);
    P thread = CreateThread(0, 0, mover, (void *)own, 0, 0);
    CHECK(own && thread);
    for (int i = 0; i < 500 && WaitForSingleObject(thread, 10); ++i) pump();
    CHECK(GetExitCodeThread(thread, &code) && code == 1);
    CloseHandle(thread);                                                            // 51
    // An early answer, as the setups of Inno Setup give it to the program that
    // starts others for them.
    u32 began = GetTickCount();
    CHECK(SendMessageW(peer, APP + 11, 0x6c830000, 0) == 0x6c830001);
    CHECK(GetTickCount() - began < 1200 && SendMessageW(peer, APP + 6, 0, 0) >> 16 == 9);
    // An answer inside a nested call belongs to that call alone.
    CHECK(SendMessageW(peer, APP + 14, me, 0) == 1);
    CHECK(outcome() == 5);                                                          // 55
    // A thread that ends inside a call leaves nothing to the next one.
    CHECK(SendMessageW(peer, APP + 14, me, 1) == 1);
    P window = 0;
    for (int i = 0; i < 500 && !window; ++i, Sleep(10)) window = SendMessageW(peer, APP + 17, 0, 0);
    CHECK(window && SendMessageW(window, APP + 16, 0, 0) == 0 && outcome() == 7);
    CHECK(SendMessageW(peer, APP + 14, me, 2) == 1 && outcome() == 40);             // 58
    // Windows without pixels have their own handles too. Setups of Inno Setup
    // send to such a window of the program that started them.
    open(L"PeerExtra", L"", 0x80000000, 0);
    P mine = hidden(0), popup = SendMessageW(peer, APP + 18, 0, 0), quiet = SendMessageW(peer, APP + 18, (P)-3, 0);
    CHECK(mine && popup && quiet && mine != popup && mine != quiet && popup != quiet);
    CHECK(IsWindow(popup) && GetWindowThreadProcessId(popup, &pid) == p.tid && pid == p.pid);// 60
    CHECK(GetClassNameW(quiet, name, 64) == 9 && same(name, L"PeerExtra") && !IsWindowVisible(quiet));
    CHECK(SendMessageW(popup, APP + 1, 7, 2) == 23 && SendMessageW(quiet, APP + 1, 7, 2) == 23);
    CHECK((u32)SendMessageW(popup, 0x4a, me, (P)&copy) == sum && SendMessageW(popup, APP + 11, 4, 0) == 5);
    CHECK(SendMessageW(mine, APP + 1, 7, 2) == 0 && DestroyWindow(mine) && !IsWindow(mine));
    CHECK(!DestroyWindow(popup) && IsWindow(popup));                                // 65
    // The owner ends inside a call. The sender must not wait forever.
    CHECK(SendMessageW(peer, APP + 7, 0, 0) == 0);
    CHECK(!WaitForSingleObject(p.process, 5000) && GetExitCodeProcess(p.process, &code) && code == 77);
    CHECK(!IsWindow(peer) && !IsWindow(inner) && !IsWindow(popup));                 // 68
    CHECK(!PostMessageW(peer, APP, 0, 0) && GetLastError() == 1400);
    CloseHandle(p.process); CloseHandle(p.thread);
    pump();
    DestroyWindow(me);
#ifdef _WIN64 // 32-bit programs follow the state of the keyboard itself.
    // The key state belongs to the queue: pressed in the high bit, toggled in the low one.
    static unsigned char keys[256];
    CHECK(GetKeyboardState(keys) && !(keys['Q'] & 0x80));
    keys['Q'] = 0x80, keys[0x90] = 1;
    CHECK(SetKeyboardState(keys) && GetKeyState('Q') < 0 && !(GetKeyState('Q') & 1) && GetKeyState(0x90) == 1);
    keys['Q'] = keys[0x90] = 0;
    CHECK(SetKeyboardState(keys) && !GetKeyState('Q') && !GetKeyState(0x90) && !SetKeyboardState(0));
#endif
    ExitProcess(0);
}
