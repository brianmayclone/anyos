// SPDX-License-Identifier: MIT
// Prints the time of messages, windows and drawing in microseconds per call.
// Each line has the median and the longest of nine rounds. Exit code 0 if all
// answers are right. The words "peer WINDOW" start the second process.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { H h; U msg; H w; intptr_t l; U time; int x, y; } Msg;
typedef struct { U size, style; void *proc; int extra, more; H module, icon, cursor, brush; const W *menu, *name; H small; } Class;
typedef struct { U size; W *a, *b, *c; U d[8]; W e, f; void *g; H in, out, err; } Startup;
typedef struct { H process, thread; U pid, tid; } Process;
API(int) QueryPerformanceCounter(int64_t *);
API(int) QueryPerformanceFrequency(int64_t *);
API(U) GetTickCount(void);
API(void) Sleep(U);
API(H) CreateThread(void *, size_t, void *, void *, U, U *);
API(H) CreateEventW(void *, int, int, const W *);
API(int) SetEvent(H);
API(U) WaitForSingleObject(H, U);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, Startup *, Process *);
API(int) GetExitCodeProcess(H, U *);
API(U) GetModuleFileNameW(H, W *, U);
API(W *) GetCommandLineW(void);
API(H) GetStdHandle(U);
API(int) WriteFile(H, const void *, U, U *, void *);
API(void) ExitProcess(U);
API(W) RegisterClassExW(const Class *);
API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API(int) DestroyWindow(H);
API(int) ShowWindow(H, int);
API(int) UpdateWindow(H);
API(int) InvalidateRect(H, const int *, int);
API(int) ValidateRect(H, const int *);
API(intptr_t) DefWindowProcW(H, U, H, intptr_t);
API(intptr_t) SendMessageW(H, U, H, intptr_t);
API(int) PostMessageW(H, U, H, intptr_t);
API(int) PeekMessageW(Msg *, H, U, U, U);
API(int) GetMessageW(Msg *, H, U, U);
API(intptr_t) DispatchMessageW(const Msg *);
API(H) SetTimer(H, H, U, void *);
API(int) KillTimer(H, H);
API(int) SetWindowTextW(H, const W *);
API(int) GetClientRect(H, int *);

API(H) GetDC(H);
API(int) ReleaseDC(H, H);
API(H) CreateCompatibleDC(H);
API(H) CreateDIBSection(H, const void *, U, void **, H, U);
API(H) SelectObject(H, H);
API(int) BitBlt(H, int, int, int, int, H, int, int, U);
API(int) TextOutW(H, int, int, const W *, int);
API(int) GdiFlush(void);
#ifdef _WIN64
API(int) UpdateLayeredWindow(H, H, const int *, const int *, H, const int *, U, const unsigned char *, U);
#endif
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { ROUNDS = 9, ANSWER = 0x8001, QUIET = 0x8002, STOP = 0x8003, HELLO = 0x8004, UNSUPPORTED = 9999 };

const int _fltused = 1; // the compiler asks for it with floating point
static int64_t frequency;
static U paints, timers, posts;
static H ready, posted, window, other, screen, memory;

static U digits(char *out, U v) {
    char t[10];
    U n = 0, k = 0;
    do t[n++] = (char)('0' + v % 10); while (v /= 10);
    while (n) out[k++] = t[--n];
    return k;
}
// Tenths of a microsecond
static U number(char *out, U v) {
    U n = digits(out, v / 10);
    out[n++] = '.', out[n++] = (char)('0' + v % 10);
    return n;
}
static void line(const char *what, U median, U longest) {
    char s[96];
    U n = 0;
    while (what[n]) s[n] = what[n], ++n;
    while (n < 40) s[n++] = ' ';
    n += number(s + n, median);
    s[n++] = ' ', s[n++] = '/', s[n++] = ' ';
    n += number(s + n, longest);
    s[n++] = '\r', s[n++] = '\n';
    WriteFile(GetStdHandle((U)-11), s, n, &n, NULL);
}
static void measure(const char *what, U calls, void (*work)(U)) {
    U took[ROUNDS];
    for (U r = 0; r < ROUNDS; ++r) {
        int64_t from, to;
        QueryPerformanceCounter(&from);
        for (U i = 0; i < calls; ++i) work(i);
        QueryPerformanceCounter(&to);
        U t = (U)((double)(to - from) * 1e7 / (double)frequency / calls), k = r;
        while (k && took[k - 1] > t) took[k] = took[k - 1], --k;
        took[k] = t;
    }
    line(what, took[ROUNDS / 2], took[ROUNDS - 1]);
}

static intptr_t __stdcall proc(H h, U msg, H w, intptr_t l) {
    if (msg == ANSWER) return (intptr_t)w + 1;
    if (msg == QUIET) return ++posts, SetEvent(posted), 0;
    if (msg == 0x113) return ++timers, 0;
    if (msg == 0x0f) return ++paints, ValidateRect(h, NULL), 0;
    if (msg == STOP) ExitProcess(0);
    return DefWindowProcW(h, msg, w, l);
}
static H make(const W *name, U style, H parent) {
    return CreateWindowExW(0, name, L"WXE message speed", style, 40, 60, 640, 480, parent, 0, 0, NULL);
}
static void classes(const W *name) {
    Class c = {.size = sizeof c, .proc = proc, .name = name};
    CHECK(RegisterClassExW(&c));
}
static void pump(void) {
    Msg m;
    while (GetMessageW(&m, 0, 0, 0) > 0) DispatchMessageW(&m);
}
static U __stdcall second(void *data) {
    (void)data;
    other = make(L"WxeSpeed", 0x80000000, 0);
    SetEvent(ready);
    pump();
    return 0;
}

static void send_own(U i) { CHECK(SendMessageW(window, ANSWER, i, 0) == (intptr_t)i + 1); }
static void send_other(U i) { CHECK(SendMessageW(other, ANSWER, i, 0) == (intptr_t)i + 1); }
static void send_late(U i) { Sleep(20), send_other(i); }
static void post_own(U i) {
    Msg m;
    CHECK(PostMessageW(window, ANSWER, i, 0) && PeekMessageW(&m, window, ANSWER, ANSWER, 1) && m.w == i);
}
static void post_other(U i) {
    (void)i;
    CHECK(PostMessageW(other, QUIET, 0, 0) && !WaitForSingleObject(posted, 5000));
}
static void peek(U i) {
    Msg m;
    (void)i, PeekMessageW(&m, 0, 0, 0, 0);
}
static void timer(U i) {
    Msg m;
    (void)i;
    U before = timers;
    while (timers == before && GetMessageW(&m, 0, 0, 0) > 0) DispatchMessageW(&m);
}
static void rect(U i) {
    int r[4];
    (void)i;
    CHECK(GetClientRect(window, r));
}
static void title(U i) { CHECK(SetWindowTextW(window, i & 1 ? L"one" : L"two")); }
static void title_late(U i) { Sleep(40), title(i); }
static void paint(U i) {
    U before = paints;
    (void)i;
    CHECK(InvalidateRect(window, NULL, 0) && UpdateWindow(window) && paints == before + 1);
}
static void hidden(U i) { (void)i; CHECK(DestroyWindow(make(L"WxeSpeed", 0x80000000, 0))); }
static void child(U i) { (void)i; CHECK(DestroyWindow(make(L"WxeSpeed", 0x50000000, window))); }
static void shown(U i) { (void)i; CHECK(DestroyWindow(make(L"WxeSpeed", 0x10cf0000, 0))); }
// A button needs the finished window, the others may be gone before that.
static void filled(U i) {
    H h = make(L"WxeSpeed", 0x00cf0000, 0);
    CHECK(i < 1000 && h && make(L"BUTTON", 0x50000000, h) && DestroyWindow(h));
}
static void blit_small(U i) { CHECK(BitBlt(screen, (int)(i & 63), 0, 32, 32, memory, 0, 0, 0xcc0020)); }
static void blit_full(U i) { (void)i; CHECK(BitBlt(screen, 0, 0, 640, 480, memory, 0, 0, 0xcc0020)); }
static void text(U i) { CHECK(TextOutW(screen, 10, (int)(i % 20) * 20, L"The quick brown fox", 19)); }

// Until the window has the new picture.
static H view;
static void show_small(U i) { CHECK(BitBlt(view, (int)(i & 63), 0, 32, 32, memory, 0, 0, 0xcc0020) && GdiFlush()); }
static void show_in(H h, const char *what, U calls) {
    CHECK(h && (view = GetDC(h)));
    Msg m;
    while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
    measure(what, calls, show_small);
    ReleaseDC(h, view);
}
#ifdef _WIN64
static void layer(U i) {
    int size[2] = {640, 480}, from[2] = {0, 0};
    unsigned char blend[4] = {0, 0, (unsigned char)(255 - (i & 1)), 1};
    CHECK(UpdateLayeredWindow(view, 0, 0, size, memory, from, 0, blend, 2));
}
#endif

static void peer(H parent) {
    window = make(L"WxeSpeedPeer", 0x80000000, 0);
    CHECK(window);
    if (!PostMessageW(parent, HELLO, window, 0)) ExitProcess(UNSUPPORTED);
    SetTimer(window, 1, 60000, NULL);
    Msg m;
    while (GetMessageW(&m, 0, 0, 0) > 0) {
        if (m.msg == 0x113) ExitProcess(1); // nobody left
        DispatchMessageW(&m);
    }
}
static void peers(void) {
    W path[300], args[340];
    U n = GetModuleFileNameW(0, path, 300), k = 0;
    static const W word[] = L"\" peer ";
    args[k++] = '"';
    for (U i = 0; i < n; ++i) args[k++] = path[i];
    for (U i = 0; word[i]; ++i) args[k++] = word[i];
    char id[10];
    U d = digits(id, (U)window);
    for (U i = 0; i < d; ++i) args[k++] = (W)id[i];
    args[k] = 0;
    Startup s = {.size = sizeof s};
    Process p;
    Msg m;
    CHECK(CreateProcessW(path, args, NULL, NULL, 0, 0, NULL, NULL, &s, &p));
    while (!PeekMessageW(&m, window, HELLO, HELLO, 1))
        if (!WaitForSingleObject(p.process, 1)) {
            U code;
            CHECK(GetExitCodeProcess(p.process, &code) && code == UNSUPPORTED);
            line("send to another process: missing", 0, 0);
            return;
        }
    H old = other;
    other = m.w;
    measure("send to another process", 50, send_other);
    PostMessageW(other, STOP, 0, 0);
    other = old;
    CHECK(!WaitForSingleObject(p.process, 5000));
}

void start(void) {
    QueryPerformanceFrequency(&frequency);
    W *line = GetCommandLineW();
    U id = 0, n = 0;
    while (line[n]) ++n;
    for (U ten = 1; n && line[n - 1] >= '0' && line[n - 1] <= '9'; --n, ten *= 10) id += (line[n - 1] - '0') * ten;
    if (n > 5 && line[n - 2] == 'r' && line[n - 3] == 'e' && line[n - 4] == 'e' && line[n - 5] == 'p') {
        classes(L"WxeSpeedPeer");
        peer(id);
        ExitProcess(1);
    }
    classes(L"WxeSpeed");
    ready = CreateEventW(NULL, 0, 0, NULL), posted = CreateEventW(NULL, 0, 0, NULL);
    window = make(L"WxeSpeed", 0x00cf0000, 0);
    CHECK(window && CreateThread(NULL, 0, second, NULL, 0, NULL) && !WaitForSingleObject(ready, 5000) && other);
    measure("send in the same thread", 20000, send_own);
    measure("post and take in the same thread", 5000, post_own);
    measure("look into the empty queue", 2000, peek);
    measure("send to another thread", 100, send_other);
    measure("send after 20 ms of rest", 10, send_late);
    measure("post to another thread, event back", 100, post_other);
    peers();
    measure("GetClientRect", 5000, rect);
    ShowWindow(window, 5);
    SetTimer(window, 7, 10, NULL);
    measure("timer of 10 ms", 20, timer);
    KillTimer(window, 7);
    measure("SetWindowText", 50, title);
    measure("SetWindowText after 40 ms of rest", 5, title_late);
    measure("invalidate and paint", 100, paint);
    measure("create a hidden window", 10, hidden);
    measure("create a window with a button", 10, filled);
    measure("create a child window", 10, child);
    measure("create a window on the screen", 3, shown);
    screen = GetDC(window), memory = CreateCompatibleDC(screen);
    struct { U size; int w, h; W planes, bits; U rest[6]; } info = {40, 640, -480, 1, 32, {0}};
    void *bits;
    H bitmap = CreateDIBSection(screen, &info, 0, &bits, 0, 0);
    CHECK(bitmap && SelectObject(memory, bitmap));
    measure("BitBlt 32 x 32 to the window", 200, blit_small);
    measure("BitBlt 640 x 480 to the window", 50, blit_full);
    measure("TextOut to the window", 200, text);
    show_in(window, "show 32 x 32 in a window of 640 x 480", 50);
    H child_window = make(L"WxeSpeed", 0x50000000, window);
    show_in(child_window, "show 32 x 32 in a child window", 50);
    DestroyWindow(child_window);
    H big = CreateWindowExW(0, L"WxeSpeed", L"WXE message speed", 0x90000000, 0, 0, 1000, 700, 0, 0, 0, NULL);
    show_in(big, "show 32 x 32 in a window of 1000 x 700", 50);
    DestroyWindow(big);
#ifdef _WIN64
    view = CreateWindowExW(0x80000, L"WxeSpeed", L"WXE message speed", 0x80000000, 40, 60, 640, 480, 0, 0, 0, NULL);
    CHECK(view);
    layer(0);
    ShowWindow(view, 5);
    measure("UpdateLayeredWindow 640 x 480", 50, layer);
    DestroyWindow(view);
#endif
    ReleaseDC(window, screen);
    ExitProcess(0);
}
