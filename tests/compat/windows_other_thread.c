// SPDX-License-Identifier: MIT
// A thread without windows reads and changes the windows of another thread: a
// top-level window, a child and a button. Prints what does not work and ends
// with the number of failures.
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
API(U) GetLastError(void);
API(void) SetLastError(U);
API(void) Sleep(U);
API(H) CreateThread(void *, uintptr_t, void *, void *, U, U *);
API(H) GetStdHandle(U);
API(int) WriteFile(H, const void *, U, U *, void *);
API(void) ExitProcess(U);
API(W) RegisterClassExW(const Class *);
API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API(intptr_t) DefWindowProcW(H, U, H, intptr_t);
API(int) GetMessageW(Msg *, H, U, U);
API(intptr_t) DispatchMessageW(const Msg *);
API(int) InvalidateRect(H, const int *, int);
API(int) ValidateRect(H, const int *);
API(int) UpdateWindow(H);
API(intptr_t) SendMessageW(H, U, H, intptr_t);
API(int) RedrawWindow(H, const int *, H, U);
API(int) GetClientRect(H, int *);
API(int) GetWindowRect(H, int *);
API(int) SetWindowTextW(H, const W *);
API(int) SetWindowTextA(H, const char *);
API(int) GetWindowTextW(H, W *, int);
API(int) GetWindowTextA(H, char *, int);
API(int) GetWindowTextLengthW(H);
API(int) ShowWindow(H, int);
API(int) SetWindowPos(H, H, int, int, int, int, U);
API(int) MoveWindow(H, int, int, int, int, int);
API(int) EnableWindow(H, int);
API(int) IsWindowEnabled(H);
API(int) IsWindowVisible(H);
API(H) GetDC(H);
API(int) ReleaseDC(H, H);
API(int) ClientToScreen(H, int *);
API(int) ScreenToClient(H, int *);

enum { TOP, CHILD, BUTTON };
static const char *const names[] = {"top: ", "child: ", "button: "};
static H windows[3];
static volatile U paints, sizes, texts;
static U failed, current;

static void check(const char *what, int ok) {
    char s[80];
    U n = 0, code = GetLastError(), k = 0;
    char t[12];
    if (!ok) {
        ++failed;
        for (const char *p = names[current]; *p; ++p) s[n++] = *p;
        while (*what) s[n++] = *what++;
        s[n++] = ' ';
        do t[k++] = (char)('0' + code % 10); while (code /= 10);
        while (k) s[n++] = t[--k];
        s[n++] = '\r', s[n++] = '\n';
        WriteFile(GetStdHandle((U)-11), s, n, &n, 0);
    }
    SetLastError(0);
}
enum { PAINT_NOW = 0x8001 }; // WM_APP + 1
static intptr_t __stdcall proc(H h, U m, H w, intptr_t l) {
    if (m == PAINT_NOW) { // no message loop runs between the two calls
        U before = paints;
        return InvalidateRect(h, 0, 0) && UpdateWindow(h) && paints == before + 1;
    }
    if (m == 0x0f) return ++paints, ValidateRect(h, 0), 0;
    if (m == 0x05) ++sizes;
    if (m == 0x0c) ++texts;
    return DefWindowProcW(h, m, w, l);
}
static int size_is(H h, int w, int height) {
    int r[4];
    return GetWindowRect(h, r) && r[2] - r[0] == w && r[3] - r[1] == height;
}
static void text(H h) {
    W wide[32] = {0};
    char narrow[32] = {0};
    U before = texts;
    check("first text", GetWindowTextW(h, wide, 32) > 2 && wide[0] == names[current][0] - 32);
    check("SetWindowTextW", SetWindowTextW(h, L"abc"));
    check("WM_SETTEXT", current == BUTTON || texts > before);
    check("GetWindowTextLengthW", GetWindowTextLengthW(h) == 3);
    check("GetWindowTextW", GetWindowTextW(h, wide, 32) == 3 && wide[0] == 'a' && !wide[3]);
    check("GetWindowTextW short", GetWindowTextW(h, wide, 3) == 2 && wide[1] == 'b' && !wide[2]);
    check("SetWindowTextA", SetWindowTextA(h, "wxyz"));
    check("GetWindowTextA", GetWindowTextA(h, narrow, 32) == 4 && narrow[3] == 'z' && !narrow[4]);
}
static void paint(H h) {
    U before = paints;
    check("InvalidateRect", InvalidateRect(h, 0, 1));
    for (int i = 0; i < 100 && paints == before; ++i) Sleep(20);
    check("WM_PAINT", paints > before);
    before = paints;
    check("UpdateWindow", InvalidateRect(h, 0, 0) && UpdateWindow(h));
    check("painted by UpdateWindow", paints > before);
    check("UpdateWindow on its own thread", SendMessageW(h, PAINT_NOW, 0, 0) == 1);
    before = paints;
    check("RedrawWindow", RedrawWindow(h, 0, 0, 0x101)); // RDW_INVALIDATE | RDW_UPDATENOW
    check("painted by RedrawWindow", paints > before);
}
static void place(H h) {
    int r[4] = {0}, p[2] = {0}, base[4] = {0};
    U before = sizes;
    check("GetClientRect", GetClientRect(h, r) && r[2] > 0 && r[3] > 0);
    check("SetWindowPos", SetWindowPos(h, 0, 20, 30, 150, 120, 0x14));
    check("size", size_is(h, 150, 120));
    if (current == CHILD) check("WM_SIZE", sizes > before);
    check("MoveWindow", MoveWindow(h, 40, 50, 160, 130, 1) && size_is(h, 160, 130));
    check("ClientToScreen", ClientToScreen(h, p));
    if (current != TOP) {
        check("ClientToScreen of the parent", ClientToScreen(windows[TOP], base));
        check("position", p[0] - base[0] == 40 && p[1] - base[1] == 50);
        check("GetWindowRect", GetWindowRect(h, r) && r[0] == p[0] && r[1] == p[1]);
    }
    check("ScreenToClient", ScreenToClient(h, p) && !p[0] && !p[1]);
}
static void state(H h) {
    ShowWindow(h, 0);
    check("hidden", !IsWindowVisible(h));
    ShowWindow(h, 8); // SW_SHOWNA
    check("shown", IsWindowVisible(h));
    EnableWindow(h, 0);
    check("disabled", !IsWindowEnabled(h));
    EnableWindow(h, 1);
    check("enabled", IsWindowEnabled(h));
    H dc = GetDC(h);
    check("GetDC", dc != 0);
    check("ReleaseDC", ReleaseDC(h, dc));
}
static U __stdcall other(void *unused) {
    (void)unused;
    Sleep(300);
    for (current = TOP; current <= BUTTON; ++current) {
        H h = windows[current];
        text(h);
        place(h);
        if (current != BUTTON) paint(h); // a button paints itself
        state(h);
    }
    ExitProcess(failed);
    return 0;
}
void start(void) {
    Class c = {sizeof c, 0, proc, 0, 0, 0, 0, 0, 0, 0, L"OtherThread", 0};
    Msg m;
    RegisterClassExW(&c);
    windows[TOP] = CreateWindowExW(0, c.name, L"Top", 0x10cf0000, 60, 60, 400, 300, 0, 0, 0, 0);
    windows[CHILD] = CreateWindowExW(0, c.name, L"Child", 0x50000000, 10, 10, 80, 60, windows[TOP], 0, 0, 0);
    windows[BUTTON] = CreateWindowExW(0, L"BUTTON", L"Button", 0x50000000, 10, 80, 80, 30, windows[TOP], 0, 0, 0);
    if (!windows[TOP] || !windows[CHILD] || !windows[BUTTON] || !CreateThread(0, 0, other, 0, 0, 0)) ExitProcess(200);
    while (GetMessageW(&m, 0, 0, 0) > 0) DispatchMessageW(&m);
    ExitProcess(201);
}
