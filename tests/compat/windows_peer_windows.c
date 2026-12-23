// SPDX-License-Identifier: MIT
// A window of another process: queries, posted and sent messages, copied
// buffers, nested calls, time limits and the end of the owner.
#define I __declspec(dllimport)
typedef unsigned short W;
typedef unsigned long long P;
typedef unsigned u32;
I void ExitProcess(u32);
I W *GetCommandLineW(void);
I u32 GetModuleFileNameW(void *, W *, u32);
I int CreateProcessW(const W *, W *, void *, void *, int, u32, void *, const W *, void *, void *);
I u32 WaitForSingleObject(P, u32);
I int GetExitCodeProcess(P, u32 *);
I int CloseHandle(P);
I u32 GetCurrentProcessId(void);
I u32 GetCurrentThreadId(void);
I u32 GetLastError(void);
I void SetLastError(u32);
I void Sleep(u32);
typedef struct { u32 size, style; void *proc; int cls, wnd; P instance, icon, cursor, brush; const W *menu, *name; P small; } Class;
typedef struct { P h; u32 msg; P w, l; u32 time; int x, y; } Msg;
I unsigned short RegisterClassExW(const Class *);
I P CreateWindowExW(u32, const W *, const W *, u32, int, int, int, int, P, P, P, void *);
I P DefWindowProcW(P, u32, P, P);
I int PeekMessageW(Msg *, P, u32, u32, u32);
I int GetMessageW(Msg *, P, u32, u32);
I P DispatchMessageW(const Msg *);
I int DestroyWindow(P);
I int IsWindow(P);
I int IsWindowVisible(P);
I u32 GetWindowThreadProcessId(P, u32 *);
I int GetClassNameW(P, W *, int);
I int GetWindowRect(P, int *);
I int GetClientRect(P, int *);
I int ClientToScreen(P, int *);
I P GetAncestor(P, u32);
I P GetWindowLongPtrW(P, int);
I P SetWindowLongPtrW(P, int, P);
I int PostMessageW(P, u32, P, P);
I P SendMessageW(P, u32, P, P);
I int SendNotifyMessageW(P, u32, P, P);
I P SendMessageTimeoutW(P, u32, P, P, u32, u32, P *);
I int InSendMessage(void);
I P GetParent(P);
I P SetParent(P, P);
I int SetWindowPos(P, P, int, int, int, int, u32);
I P BeginPaint(P, void *);
I P CreateSolidBrush(u32);
I int DeleteObject(P);
I int FillRect(P, const int *, P);
I int InvalidateRect(P, const int *, int);
I int EndPaint(P, const void *);
enum { APP = 0x8000 };
#define CHECK(x) do { ++step; if (!(x)) ExitProcess(step); } while (0)
typedef struct { P tag; u32 bytes; const void *data; } Copy;

static P peer;       // window of the other side
static u32 posted, notified, nested;
static P proc(P h, u32 m, P w, P l) {
    switch (m) {
    case 15: {
        P paint[9], brush = CreateSolidBrush((u32)GetWindowLongPtrW(h, -21));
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
    case APP + 6: return posted + (notified << 16);
    case APP + 8: return GetParent(h) == w && GetAncestor(h, 1) == (w ? w : 1);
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
static void pump(void) {
    Msg m;
    while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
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
static u32 spawn(W mark, P window, void *out) {
    static W path[260], line[40], digits[20];
    static u32 startup[26] = {104};
    int n = 0;
    W *q = line;
    if (!GetModuleFileNameW(0, path, 260)) return 0;
    *q++ = 'p'; *q++ = ' '; *q++ = mark;
    for (P v = window; v; v /= 10) digits[n++] = (W)('0' + v % 10);
    while (n) *q++ = digits[--n];
    *q = 0;
    return CreateProcessW(path, line, 0, 0, 0, 0, 0, 0, startup, out);
}
void mainCRTStartup(void) {
    u32 step = 0, pid = 0, code = 0;
    struct { P process, thread; u32 pid, tid; } p;
    W *args = GetCommandLineW();
    for (W *a = args; *a; ++a) {
        if (*a == '#') child(number(a + 1));
        if (*a == '+') embedded(number(a + 1));
        if (*a == '=') {
            P h = colored(L"Outside", 0xf0f0f0, 0x10cf0000, 200, 150, 500, 350, 0);
            if (!h || !spawn('+', h, &p)) ExitProcess(93);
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
    CHECK(in && GetParent(in) == peer && GetAncestor(in, 1) == peer);
    CHECK(GetWindowRect(peer, r) && GetWindowRect(in, c) && c[0] == r[0] + 10 && c[1] == r[1] + 20
        && c[2] - c[0] == 60 && c[3] - c[1] == 40);
    CHECK(SetWindowPos(in, 0, 5, 6, 80, 90, 0x14) && GetWindowRect(in, c) && c[0] == r[0] + 5
        && c[1] == r[1] + 6 && c[2] - c[0] == 80 && c[3] - c[1] == 90);
    CHECK(GetWindowThreadProcessId(in, &pid) == GetCurrentThreadId() && pid == GetCurrentProcessId());
    CHECK(DestroyWindow(in) && !IsWindow(in));                                      // 30
    CHECK(SetParent(me, peer) && GetParent(me) == peer);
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
    // The owner ends inside a call. The sender must not wait forever.
    CHECK(SendMessageW(peer, APP + 7, 0, 0) == 0);
    CHECK(!WaitForSingleObject(p.process, 5000) && GetExitCodeProcess(p.process, &code) && code == 77);
    CHECK(!IsWindow(peer) && !IsWindow(inner));                                     // 42
    CHECK(!PostMessageW(peer, APP, 0, 0) && GetLastError() == 1400);
    CloseHandle(p.process); CloseHandle(p.thread);
    pump();
    DestroyWindow(me);
    ExitProcess(0);
}
