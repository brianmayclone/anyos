// SPDX-License-Identifier: MIT
// A child window inside a window of another thread, as players show pictures.
// The exit code names the line of the first failed check.
typedef unsigned U;
typedef unsigned long long P;
#define API __declspec(dllimport)
typedef struct { P window; U message; P w, l; U time; int x, y; U more[2]; } Msg;
typedef struct { U style; P (*proc)(P, U, P, P); int class_extra, window_extra; P instance, icon, cursor, back; const char *menu, *name; } Class;
API P CreateWindowExA(U, const char *, const char *, U, int, int, int, int, P, P, P, void *);
API U RegisterClassA(const Class *);
API int UnregisterClassA(const char *, P);
API int GetMessageA(Msg *, P, U, U);
API int PeekMessageA(Msg *, P, U, U, U);
API P DispatchMessageA(const Msg *);
API P DefWindowProcA(P, U, P, P);
API P SendMessageA(P, U, P, P);
API int PostMessageA(P, U, P, P);
API void PostQuitMessage(int);
API int DestroyWindow(P);
API int IsWindow(P);
API int IsChild(P, P);
API int IsWindowVisible(P);
API int ShowWindow(P, int);
API int SetWindowPos(P, P, int, int, int, int, U);
API P GetParent(P);
API P GetAncestor(P, U);
API int GetClientRect(P, int *);
API int GetWindowRect(P, int *);
API int ClientToScreen(P, int *);
API U GetWindowThreadProcessId(P, U *);
API P GetWindowLongPtrA(P, int);
API U GetCurrentThreadId(void);
API P CreateThread(void *, P, U (*)(void *), void *, U, U *);
API U WaitForSingleObject(P, U);
API int GetExitCodeThread(P, U *);
API U GetTickCount(void);
API void Sleep(U);
API __declspec(noreturn) void ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static volatile P parent, child, inner, full;
static volatile int created, ended, sent;
static P procedure(P h, U message, P w, P l) {
    switch (message) {
    case 1: ++created; return 0;
    case 2:
        if (h != full) ++ended;
        if (h == child) PostQuitMessage(3);
        return 0;
    case 0x401: ++sent; return GetCurrentThreadId() == GetWindowThreadProcessId(h, 0) ? w + l : 0;
    }
    return DefWindowProcA(h, message, w, l);
}
static U video(void *by_parent) {
    U self = GetCurrentThreadId();
    int at[2] = {0}, r[4] = {0};
    P h = CreateWindowExA(4, "thread child", "picture", 0x52000000, 20, 10, 200, 100, parent, 0, 0, 0);
    CHECK(h);
    child = h;
    CHECK(created == 2 && GetParent(h) == parent && GetAncestor(h, 2) == parent && IsChild(parent, h));
    CHECK(GetWindowThreadProcessId(h, 0) == self && GetWindowLongPtrA(h, -16) & 0x40000000);
    CHECK(GetClientRect(h, r) && r[2] == 200 && r[3] == 100 && IsWindowVisible(h));
    CHECK(ClientToScreen(parent, at) && GetWindowRect(h, r) && r[0] == at[0] + 20 && r[1] == at[1] + 10);
    CHECK(SetWindowPos(h, 0, 0, 0, 160, 90, 0x14) && GetClientRect(h, r) && r[2] == 160 && r[3] == 90);
    CHECK(GetWindowRect(h, r) && r[0] == at[0] && r[1] == at[1]);
    // A picture inside of the child, and a window of its own on this thread.
    inner = CreateWindowExA(0, "thread child", "inner", 0x50000000, 0, 0, 50, 40, h, 0, 0, 0);
    CHECK(inner && GetParent(inner) == h && IsChild(parent, inner) && GetAncestor(inner, 2) == parent);
    full = CreateWindowExA(0, "thread child", "full", 0x02cf0000, 0, 0, 300, 200, 0, 0, 0, 0);
    CHECK(full && !GetParent(full));
    CHECK(SendMessageA(parent, 0x401, 4, 5) == 9);
    CHECK(PostMessageA(parent, 0x402, 0, 0));
    Msg m;
    while (GetMessageA(&m, 0, 0, 0)) {
        if (!by_parent && m.message == 0x403) DestroyWindow(h);
        else DispatchMessageA(&m);
    }
    CHECK(m.w == 3);
    CHECK(!IsWindow(h));
    CHECK(!IsWindow(inner));
    DestroyWindow(full);
    return 5;
}
// More children than fit into a small list. Each ends exactly once.
enum { MANY = 20 };
static P many[MANY];
static volatile U made;
static U several(void *unused) {
    Msg m;
    (void)unused;
    for (int i = 0; i < MANY; ++i) CHECK(many[i] = CreateWindowExA(4, "thread child", "one of many", 0x50000000, i * 10, 0, 8, 8, parent, 0, 0, 0));
    CHECK(PeekMessageA(&m, 0, 0, 0, 0) || 1);
    made = 1;
    const U start = GetTickCount();
    for (int left = MANY; left;) {
        CHECK(GetTickCount() - start < 30000);
        while (PeekMessageA(&m, 0, 0, 0, 1)) DispatchMessageA(&m);
        left = 0;
        for (int i = 0; i < MANY; ++i) left += !!IsWindow(many[i]);
        Sleep(5);
    }
    return 6;
}
static void end_many(void) {
    created = ended = 0, child = 0;
    CHECK(parent = CreateWindowExA(0, "thread child", "parent", 0x12cf0000, 100, 100, 400, 300, 0, 0, 0, 0));
    P thread = CreateThread(0, 0, several, 0, 0, 0);
    const U start = GetTickCount();
    Msg m;
    while (WaitForSingleObject(thread, 5)) {
        CHECK(GetTickCount() - start < 60000);
        while (PeekMessageA(&m, 0, 0, 0, 1)) DispatchMessageA(&m);
        if (made == 1) {
            made = 2;
            CHECK(created == MANY + 1 && DestroyWindow(parent));
        }
    }
    U code = 0;
    CHECK(GetExitCodeThread(thread, &code) && code == 6 && ended == MANY + 1);
}
// The parent goes at any moment while another thread creates children in it.
// None may stay behind, and none may move into the next window.
enum { ROUNDS = 40 };
static volatile U stop, tried, got;
static volatile P target;
static U creator(void *unused) {
    Msg m;
    (void)unused;
    while (!stop) {
        const P up = target;
        if (!up) continue;
        const P h = CreateWindowExA(4, "thread child", "short", 0x50000000, 5, 5, 20, 20, up, 0, 0, 0);
        ++tried;
        if (!h) continue;
        ++got;
        const U start = GetTickCount();
        while (IsWindow(h)) {
            CHECK(GetTickCount() - start < 20000);
            while (PeekMessageA(&m, 0, 0, 0, 1)) DispatchMessageA(&m);
            if (target != up && !IsWindow(up)) Sleep(1);
        }
    }
    return 7;
}
static void race(void) {
    child = 0;
    P thread = CreateThread(0, 0, creator, 0, 0, 0);
    Msg m;
    for (U i = 0; i < ROUNDS; ++i) {
        const P h = CreateWindowExA(0, "thread child", "parent", 0x12cf0000, 100, 100, 400, 300, 0, 0, 0, 0);
        CHECK(h);
        const U before = tried;
        target = h;
        const U start = GetTickCount();
        // In turns: while the child is created, and shortly after.
        while (GetTickCount() - start < i % 8 * 12 || (i % 8 == 7 && tried == before)) {
            CHECK(GetTickCount() - start < 20000);
            while (PeekMessageA(&m, 0, 0, 0, 1)) DispatchMessageA(&m);
        }
        target = 0;
        CHECK(DestroyWindow(h));
    }
    stop = 1;
    const U start = GetTickCount();
    while (WaitForSingleObject(thread, 5)) {
        CHECK(GetTickCount() - start < 30000);
        while (PeekMessageA(&m, 0, 0, 0, 1)) DispatchMessageA(&m);
    }
    U code = 0;
    CHECK(GetExitCodeThread(thread, &code) && code == 7);
    CHECK(got && tried);
}
void mainCRTStartup(void) {
    Class c = {.style = 0x28, .proc = procedure, .name = "thread child"};
    CHECK(RegisterClassA(&c));
    for (int by_parent = 0; by_parent < 2; ++by_parent) {
        created = ended = sent = 0, full = 0;
        parent = CreateWindowExA(0, "thread child", "parent", 0x12cf0000, 100, 100, 400, 300, 0, 0, 0, 0);
        CHECK(parent);
        P thread = CreateThread(0, 0, video, by_parent ? (void *)1 : 0, 0, 0);
        const U start = GetTickCount();
        Msg m;
        int ready = 0;
        while (WaitForSingleObject(thread, 5)) {
            CHECK(GetTickCount() - start < 15000);
            while (PeekMessageA(&m, 0, 0, 0, 1)) {
                if (m.message == 0x402) ready = 1;
                else DispatchMessageA(&m);
            }
            if (ready != 1) continue;
            ready = 2;
            CHECK(sent == 1 && SendMessageA(child, 0x401, 1, 2) == 3 && sent == 2);
            CHECK(ShowWindow(child, 0) && !IsWindowVisible(child) && !ShowWindow(child, 5) && IsWindowVisible(child));
            if (by_parent) CHECK(DestroyWindow(parent) && !IsWindow(parent));
            else CHECK(PostMessageA(child, 0x403, 0, 0));
        }
        U code = 0;
        CHECK(GetExitCodeThread(thread, &code) && code == 5);
        CHECK(by_parent || (IsWindow(parent) && DestroyWindow(parent)));
        CHECK(created == 4 && ended == 3);
    }
    end_many();
    race();
    CHECK(UnregisterClassA("thread child", 0));
    ExitProcess(0);
}
