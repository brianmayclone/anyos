// SPDX-License-Identifier: MIT
// A message loop sleeps until something is due. Another thread sets a timer,
// asks for a repaint, posts a message or signals an event meanwhile. Prints how
// long each of them took to arrive, median and longest in microseconds.
#include <stdint.h>
#define API(t) __declspec(dllimport) t __stdcall
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { H h; U msg; H w; intptr_t l; U time; int x, y; } Msg;
typedef struct {
    U size, style;
    void *proc;
    int extra, more;
    H module, icon, cursor, brush;
    const W *menu, *name;
    H small;
} Class;
API(int) QueryPerformanceCounter(int64_t *);
API(int) QueryPerformanceFrequency(int64_t *);
API(void) Sleep(U);
API(H) CreateThread(void *, uintptr_t, void *, void *, U, U *);
API(H) CreateEventW(void *, int, int, const W *);
API(int) SetEvent(H);
API(U) WaitForSingleObject(H, U);
API(H) GetStdHandle(U);
API(int) WriteFile(H, const void *, U, U *, void *);
API(void) ExitProcess(U);
API(W) RegisterClassExW(const Class *);
API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API(intptr_t) DefWindowProcW(H, U, H, intptr_t);
API(int) InvalidateRect(H, const int *, int);
API(int) ValidateRect(H, const int *);
API(int) UpdateWindow(H);
API(int) PostMessageW(H, U, H, intptr_t);
API(int) PeekMessageW(Msg *, H, U, U, U);
API(int) GetMessageW(Msg *, H, U, U);
API(intptr_t) DispatchMessageW(const Msg *);
API(H) SetTimer(H, H, U, void *);
API(int) KillTimer(H, H);
API(U) MsgWaitForMultipleObjectsEx(U, const H *, U, U, U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

enum { ROUNDS = 25, TIMER, PAINT, POST, EVENT, CHILD, KINDS, USER = 0x8001 };
const int _fltused = 1; // the compiler asks for it with floating point
static H window, child, go, event;
static volatile U kind;
static volatile int64_t sent, came;
static int64_t frequency;

static int64_t now(void) {
    int64_t t;
    QueryPerformanceCounter(&t);
    return t;
}
static intptr_t __stdcall proc(H h, U msg, H w, intptr_t l) {
    if (msg == 0x0f) { // WM_PAINT
        if ((kind == PAINT && h == window) || (kind == CHILD && h == child)) came = now();
        return ValidateRect(h, 0), 0;
    }
    if (msg == 0x113 && kind == TIMER) return came = now(), KillTimer(h, w), 0; // WM_TIMER
    if (msg == USER && kind == POST) return came = now(), 0;
    return DefWindowProcW(h, msg, w, l);
}
static U __stdcall sender(void *unused) {
    (void)unused;
    for (;;) {
        WaitForSingleObject(go, UINT32_MAX);
        Sleep(30); // The loop is asleep by now.
        // The receiver may start the next measurement before this call returns.
        const U action = kind;
        sent = now();
        if (action == TIMER) CHECK(SetTimer(window, 7, 20, 0));
        else if (action == PAINT) CHECK(InvalidateRect(window, 0, 0));
        else if (action == CHILD) CHECK(InvalidateRect(child, 0, 0));
        else if (action == POST) CHECK(PostMessageW(window, USER, 0, 0));
        else if (action == EVENT) CHECK(SetEvent(event));
    }
}
static U decimal(char *out, U v) {
    char t[10];
    U n = 0, k = 0;
    do t[n++] = (char)('0' + v % 10); while (v /= 10);
    while (n) out[k++] = t[--n];
    return k;
}
static void line(const char *what, U median, U longest) {
    char s[64];
    U n = 0;
    while (what[n]) s[n] = what[n], ++n;
    while (n < 28) s[n++] = ' ';
    n += decimal(s + n, median);
    s[n++] = ' ', s[n++] = '/', s[n++] = ' ';
    n += decimal(s + n, longest);
    s[n++] = '\r', s[n++] = '\n';
    WriteFile(GetStdHandle((U)-11), s, n, &n, 0);
}
static void drain(void) {
    Msg m;
    while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
}
static void measure(const char *what, U which) {
    U took[ROUNDS];
    for (U r = 0; r < ROUNDS; ++r) {
        Msg m;
        drain();
        came = 0, kind = which;
        SetEvent(go);
        if (which == EVENT) {
            U got;
            while ((got = MsgWaitForMultipleObjectsEx(1, &event, 5000, 0x4ff, 4)) == 1) drain();
            CHECK(got == 0);
            came = now();
        }
        while (!came) {
            CHECK(GetMessageW(&m, 0, 0, 0) > 0);
            DispatchMessageW(&m);
        }
        U t = (U)((double)(came - sent) * 1e6 / (double)frequency), k = r;
        CHECK(which != TIMER || t >= 18000); // never early, up to the clock's step
        while (k && took[k - 1] > t) took[k] = took[k - 1], --k;
        took[k] = t;
    }
    line(what, took[ROUNDS / 2], took[ROUNDS - 1]);
}
// A wait with a limit ends neither early nor much too late.
static void limit(U ms) {
    drain();
    int64_t from = now();
    CHECK(MsgWaitForMultipleObjectsEx(1, &event, ms, 0, 0) == 258);
    U t = (U)((double)(now() - from) * 1e6 / (double)frequency);
    CHECK(t + 2000 >= ms * 1000 && t < 2000000);
}
void start(void) {
    Class c = {sizeof c, 0, proc, 0, 0, 0, 0, 0, 0, 0, L"LoopWakes", 0};
    QueryPerformanceFrequency(&frequency);
    CHECK(RegisterClassExW(&c));
    CHECK(window = CreateWindowExW(0, c.name, L"Loop", 0x10cf0000, 60, 60, 300, 200, 0, 0, 0, 0));
    CHECK(child = CreateWindowExW(0, c.name, 0, 0x50000000, 10, 10, 80, 60, window, 0, 0, 0));
    CHECK(go = CreateEventW(0, 0, 0, 0));
    CHECK(event = CreateEventW(0, 0, 0, 0));
    CHECK(CreateThread(0, 0, sender, 0, 0, 0));
    UpdateWindow(window);
    measure("timer of 20 ms", TIMER);
    measure("repaint", PAINT);
    measure("repaint of a child", CHILD);
    measure("posted message", POST);
    measure("event", EVENT);
    limit(3), limit(25);
    ExitProcess(0);
}
