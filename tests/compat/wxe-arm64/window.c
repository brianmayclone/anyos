// SPDX-License-Identifier: MIT
// Native ARM64 Win32 GUI probe. Only the owner thread runs the window proc.
typedef unsigned DWORD;
typedef unsigned short WCHAR;
typedef unsigned long long WPARAM;
typedef long long LPARAM, LRESULT;
typedef void *HANDLE;
typedef LRESULT (*WndProc)(HANDLE, DWORD, WPARAM, LPARAM);
typedef struct { int left, top, right, bottom; } RECT;
typedef struct {
    DWORD size, style;
    WndProc proc;
    int class_extra, window_extra;
    HANDLE instance, icon, cursor, background;
    const WCHAR *menu, *name;
    HANDLE icon_small;
} WNDCLASSEXW;
typedef struct {
    HANDLE hwnd;
    DWORD message;
    WPARAM w;
    LPARAM l;
    DWORD time;
    int x, y;
    DWORD reserved;
} MSG;
typedef struct {
    HANDLE dc;
    int erase;
    RECT rect;
    int restore, update;
    unsigned char reserved[32];
} PAINTSTRUCT;
_Static_assert(sizeof(WNDCLASSEXW) == 80 && sizeof(MSG) == 48 &&
               sizeof(PAINTSTRUCT) == 72, "Win64 ABI");

#define IMPORT __declspec(dllimport)
IMPORT HANDLE GetModuleHandleW(const WCHAR *);
IMPORT DWORD GetCurrentThreadId(void);
IMPORT HANDLE CreateThread(void *, WPARAM, DWORD (*)(void *), void *, DWORD, DWORD *);
IMPORT DWORD WaitForSingleObject(HANDLE, DWORD);
IMPORT int GetExitCodeThread(HANDLE, DWORD *);
IMPORT int CloseHandle(HANDLE);
IMPORT __declspec(noreturn) void ExitProcess(DWORD);
IMPORT unsigned short RegisterClassExW(const WNDCLASSEXW *);
IMPORT HANDLE CreateWindowExW(DWORD, const WCHAR *, const WCHAR *, DWORD, int, int,
                              int, int, HANDLE, HANDLE, HANDLE, void *);
IMPORT LRESULT DefWindowProcW(HANDLE, DWORD, WPARAM, LPARAM);
IMPORT int ShowWindow(HANDLE, int);
IMPORT int UpdateWindow(HANDLE);
IMPORT int GetMessageW(MSG *, HANDLE, DWORD, DWORD);
IMPORT int TranslateMessage(const MSG *);
IMPORT LRESULT DispatchMessageW(const MSG *);
IMPORT HANDLE BeginPaint(HANDLE, PAINTSTRUCT *);
IMPORT int EndPaint(HANDLE, const PAINTSTRUCT *);
IMPORT HANDLE CreateSolidBrush(DWORD);
IMPORT int DeleteObject(HANDLE);
IMPORT int FillRect(HANDLE, const RECT *, HANDLE);
IMPORT int TextOutW(HANDLE, int, int, const WCHAR *, int);
IMPORT WPARAM SetTimer(HANDLE, WPARAM, DWORD, void *);
IMPORT int KillTimer(HANDLE, WPARAM);
IMPORT int PostMessageW(HANDLE, DWORD, WPARAM, LPARAM);
IMPORT LRESULT SendMessageW(HANDLE, DWORD, WPARAM, LPARAM);
IMPORT int DestroyWindow(HANDLE);
IMPORT int IsWindow(HANDLE);
IMPORT void PostQuitMessage(int);

enum {
    WM_DESTROY = 2, WM_PAINT = 15, WM_TIMER = 0x113,
    WM_SENT = 0x8010, WM_POSTED = 0x8011, TIMER = 7
};
#define REQUEST 0x1234567887654321ULL
#define ARGUMENT (-0x765432101234567LL)
#define RESPONSE 0x234567890abcdef1LL
static DWORD owner, painted, sent, posted, ticks, destroyed;

static void paint(HANDLE hwnd) {
    static const WCHAR text[] = L"anyOS WXE ARM64";
    PAINTSTRUCT ps;
    HANDLE dc = BeginPaint(hwnd, &ps);
    if (!dc || ps.dc != dc) ExitProcess(61);
    HANDLE brush = CreateSolidBrush(0x00dceeff);
    if (!brush || !FillRect(dc, &ps.rect, brush)) ExitProcess(62);
    if (!DeleteObject(brush)) ExitProcess(63);
    if (!TextOutW(dc, 12, 12, text, sizeof(text) / sizeof(WCHAR) - 1)) ExitProcess(64);
    if (!EndPaint(hwnd, &ps)) ExitProcess(65);
    painted++;
}

typedef LRESULT (*Subclass)(HANDLE, DWORD, WPARAM, LPARAM, WPARAM, WPARAM);
IMPORT int InitCommonControlsEx(const DWORD *);
IMPORT int SetWindowSubclass(HANDLE, Subclass, WPARAM, WPARAM);
IMPORT int GetWindowSubclass(HANDLE, Subclass, WPARAM, WPARAM *);
IMPORT int RemoveWindowSubclass(HANDLE, Subclass, WPARAM);
IMPORT LRESULT DefSubclassProc(HANDLE, DWORD, WPARAM, LPARAM);
static int intercepted, root_move, root_size;
static LRESULT intercept(HANDLE h, DWORD m, WPARAM w, LPARAM l, WPARAM id, WPARAM ref) {
    if (id != REQUEST || ref != REQUEST + 1) ExitProcess(83);
    if (m == WM_SENT) intercepted++;
    return DefSubclassProc(h, m, w, l);
}

static LRESULT procedure(HANDLE hwnd, DWORD message, WPARAM w, LPARAM l) {
    if (GetCurrentThreadId() != owner) ExitProcess(66);
    switch (message) {
    case 3: ++root_move; break;
    case 5: ++root_size; break;
    case WM_PAINT:
        paint(hwnd);
        return 0;
    case WM_SENT:
        if (intercepted != 1 || w != REQUEST || l != ARGUMENT || sent++) ExitProcess(67);
        return RESPONSE;
    case WM_POSTED:
        if (w != REQUEST + 1 || l != ARGUMENT - 1 || sent != 1 || posted++)
            ExitProcess(68);
        return 0;
    case WM_TIMER:
        if (w != TIMER) break;
        if (++ticks > 500) ExitProcess(69);
        // The worker posts only after SendMessage returned. Destruction
        // therefore cannot race an outstanding cross-thread send.
        if (painted && posted) {
            if (!KillTimer(hwnd, TIMER)) ExitProcess(70);
            if (!RemoveWindowSubclass(hwnd, intercept, REQUEST)) ExitProcess(84);
            if (!DestroyWindow(hwnd)) ExitProcess(71);
        }
        return 0;
    case WM_DESTROY:
        destroyed++;
        PostQuitMessage(42);
        return 0;
    }
    return DefWindowProcW(hwnd, message, w, l);
}

static DWORD worker(void *hwnd) {
    if (GetCurrentThreadId() == owner) ExitProcess(72);
    if (SendMessageW(hwnd, WM_SENT, REQUEST, ARGUMENT) != RESPONSE) ExitProcess(73);
    if (!PostMessageW(hwnd, WM_POSTED, REQUEST + 1, ARGUMENT - 1)) ExitProcess(74);
    return 42;
}

IMPORT int OpenClipboard(HANDLE);
IMPORT int EmptyClipboard(void);
IMPORT HANDLE SetClipboardData(DWORD, HANDLE);
IMPORT int CloseClipboard(void);
IMPORT int IsClipboardFormatAvailable(DWORD);
IMPORT HANDLE GlobalAlloc(DWORD, WPARAM);
IMPORT void *GlobalLock(HANDLE);
IMPORT int GlobalUnlock(HANDLE);
IMPORT DWORD WxeClipboardText(DWORD, WCHAR *, DWORD);

// Read back through the compositor so a process-local copy cannot pass.
static void clipboard(HANDLE hwnd) {
    static const WCHAR text[] = L"ARM\r\n64";
    HANDLE data = GlobalAlloc(2, sizeof(text));
    WCHAR *dst = data ? GlobalLock(data) : 0;
    if (!dst) ExitProcess(90);
    for (DWORD i = 0; i < sizeof(text) / sizeof(WCHAR); ++i) dst[i] = text[i];
    GlobalUnlock(data);
    if (!OpenClipboard(hwnd) || !EmptyClipboard() ||
        SetClipboardData(13, data) != data || !CloseClipboard()) ExitProcess(91);
    if (!IsClipboardFormatAvailable(13) || !IsClipboardFormatAvailable(1)) ExitProcess(92);
    WCHAR native[16];
    if (WxeClipboardText(0, native, 16) != 6) ExitProcess(93);
    for (DWORD i = 0; i < 6; ++i)
        if (native[i] != L"ARM\n64"[i]) ExitProcess(94);
}

IMPORT DWORD GetLastError(void);
IMPORT int GetClassNameW(HANDLE, WCHAR *, int);
IMPORT int GetClassNameA(HANDLE, char *, int);
IMPORT HANDLE GetDesktopWindow(void);
IMPORT int IsWindowEnabled(HANDLE);
IMPORT int IsZoomed(HANDLE);
IMPORT HANDLE GetWindow(HANDLE, DWORD);
IMPORT HANDLE GetAncestor(HANDLE, DWORD);
IMPORT int IsChild(HANDLE, HANDLE);
IMPORT int IsIconic(HANDLE);
IMPORT HANDLE GetForegroundWindow(void);
IMPORT HANDLE GetTopWindow(HANDLE);

static void class_name(HANDLE window, const WCHAR *expected, DWORD failure) {
    WCHAR wide[32];
    char ansi[32];
    int length = 0;
    while (expected[length]) ++length;
    if (GetClassNameW(window, wide, 32) != length ||
        GetClassNameA(window, ansi, 32) != length) ExitProcess(failure);
    for (int i = 0; i <= length; ++i)
        if (wide[i] != expected[i] || ansi[i] != expected[i]) ExitProcess(failure);
    // Capacity includes the NUL. The first element beyond it stays intact.
    wide[4] = 0x1234;
    ansi[4] = '!';
    if (GetClassNameW(window, wide, 4) != 3 || wide[3] || wide[4] != 0x1234 ||
        GetClassNameA(window, ansi, 4) != 3 || ansi[3] || ansi[4] != '!') ExitProcess(failure + 1);
    for (int i = 0; i < 3; ++i)
        if (wide[i] != expected[i] || ansi[i] != expected[i]) ExitProcess(failure + 1);
}

IMPORT int SetWindowPos(HANDLE, HANDLE, int, int, int, int, DWORD);
IMPORT int MoveWindow(HANDLE, int, int, int, int, int);
IMPORT int GetClientRect(HANDLE, RECT *);
IMPORT int GetWindowRect(HANDLE, RECT *);
typedef struct {
    HANDLE hwnd, after;
    int x, y, width, height;
    DWORD flags;
} WINDOWPOS;
_Static_assert(sizeof(WINDOWPOS) == 40, "Win64 WINDOWPOS");

static int changing, changed, moves, sizes, suppress, edit;
static DWORD position, extent;

static LRESULT child_proc(HANDLE h, DWORD m, WPARAM w, LPARAM l) {
    if (m == 0x46 || m == 0x47) {
        WINDOWPOS *p = (WINDOWPOS *)l;
        if (!p || p->hwnd != h || w || GetCurrentThreadId() != owner) ExitProcess(124);
        if (m == 0x46) { // WM_WINDOWPOSCHANGING
            ++changing;
            if (edit) {
                if (p->x != 8 || p->width != 60) ExitProcess(125);
                p->x = 17;
                p->width = 95;
            }
        } else { // WM_WINDOWPOSCHANGED
            ++changed;
            if (edit && (p->x != 17 || p->width != 95)) ExitProcess(126);
            if (suppress) return 0;
        }
    }
    if (m == 3) ++moves, position = (DWORD)l;
    if (m == 5) ++sizes, extent = (DWORD)l;
    // Destroying the child must not post WM_QUIT for its parent.
    return DefWindowProcW(h, m, w, l);
}

static void placement(HANDLE host) {
    RECT initial, bounds;
    if (!GetWindowRect(host, &initial)) ExitProcess(127);
    changing = changed = moves = sizes = 0;
    // Same sequence as windows_child_paint.c. Consuming WM_WINDOWPOSCHANGED
    // suppresses WM_MOVE and WM_SIZE. SWP_NOSENDCHANGING skips only the edit.
    suppress = 1;
    if (!MoveWindow(host, 0, 0, 150, 70, 1) || changing != 1 || changed != 1 || sizes || moves)
        ExitProcess(128);
    suppress = 0;
    if (!SetWindowPos(host, 0, 10, 10, 200, 80, 0x414) ||
        changing != 1 || changed != 2 || sizes != 1 || moves != 1 ||
        !GetClientRect(host, &bounds) || bounds.left || bounds.top ||
        bounds.right != 200 || bounds.bottom != 80) ExitProcess(129);
    if (!MoveWindow(host, 10, 10, 200, 80, 1) || changing != 2 || sizes != 1 || moves != 1 ||
        !MoveWindow(host, 11, 10, 200, 80, 1) || sizes != 1 || moves != 2 ||
        !MoveWindow(host, 11, 10, 199, 80, 1) || sizes != 2 || moves != 2 ||
        !MoveWindow(host, 10, 10, 200, 80, 1) || sizes != 3 || moves != 3)
        ExitProcess(130);

    edit = 1;
    if (!MoveWindow(host, 8, 12, 60, 55, 0) || moves != 4 || sizes != 4 ||
        position != (17 | 12 << 16) || extent != (95 | 55 << 16)) ExitProcess(131);
    edit = 0;
    // Ignore the size, then the position. The initial parent-relative origin was (4,4).
    if (!SetWindowPos(host, 0, 20, 15, 0, 0, 0x15) || sizes != 4 || moves != 5 ||
        !SetWindowPos(host, 0, 0, 0, 91, 52, 0x16) || sizes != 5 || moves != 5 ||
        !GetWindowRect(host, &bounds) || bounds.left != initial.left + 16 ||
        bounds.top != initial.top + 11 || bounds.right - bounds.left != 91 ||
        bounds.bottom - bounds.top != 52) ExitProcess(132);
}

IMPORT LRESULT SendMessageA(HANDLE, DWORD, WPARAM, LPARAM);

static unsigned list_calls;
static LRESULT list_intercept(HANDLE h, DWORD m, WPARAM w, LPARAM l, WPARAM id, WPARAM data) {
    if (m == 0x189 && w == 1) { // Re-enter the same list with a Unicode LB_GETTEXT.
        WCHAR nested[8] = {0};
        ++list_calls;
        if (SendMessageW(h, m, 0, (LPARAM)nested) != 5 || nested[1] != 'l' || nested[5])
            ExitProcess(175);
    }
    return DefSubclassProc(h, m, w, l);
}

static void list_boxes(HANDLE parent, HANDLE module) {
    enum { ADD = 0x180, DROP = 0x182, SELECT = 0x185, CURRENT = 0x186,
           GET_CURRENT = 0x188, TEXT = 0x189, COUNT = 0x18b, SELECTION = 0x191,
           DATA = 0x199, SET_DATA = 0x19a, FIND_EXACT = 0x1a2 };
    HANDLE list = CreateWindowExW(0, L"LISTBOX", L"", 0x40000002, 0, 0, 140, 80,
                                  parent, (HANDLE)33, module, 0);
    WCHAR wide[8];
    char ansi[8];
    if (!list || SendMessageW(list, ADD, 0, (LPARAM)L"Beta") != 0 ||
        SendMessageA(list, ADD, 0, (LPARAM)"Alpha") != 0 ||
        SendMessageW(list, COUNT, 0, 0) != 2) ExitProcess(171);
    if (SendMessageW(list, TEXT, 0, (LPARAM)wide) != 5 || wide[0] != 'A' || wide[5] ||
        SendMessageA(list, TEXT, 1, (LPARAM)ansi) != 4 || ansi[0] != 'B' || ansi[4] ||
        SendMessageA(list, FIND_EXACT, -1, (LPARAM)"BETA") != 1) ExitProcess(172);
    char forwarded[16] = {0};
    if (!SetWindowSubclass(list, list_intercept, 35, 0) ||
        SendMessageA(list, TEXT, 1, (LPARAM)forwarded) != 4 ||
        list_calls != 1 || forwarded[1] != 'e' || forwarded[3] != 'a' || forwarded[4] ||
        !RemoveWindowSubclass(list, list_intercept, 35)) ExitProcess(176);
    if (SendMessageW(list, CURRENT, 1, 0) != 1 || SendMessageW(list, SET_DATA, 1, REQUEST) ||
        SendMessageW(list, DROP, 0, 0) != 1 || SendMessageW(list, GET_CURRENT, 0, 0) ||
        SendMessageW(list, DATA, 0, 0) != REQUEST || !DestroyWindow(list)) ExitProcess(173);
    list = CreateWindowExW(0, (const WCHAR *)0x83, L"", 0x40000008, 0, 0, 140, 80,
                           parent, (HANDLE)34, module, 0);
    int indices[] = {-1, -1, 99};
    if (!list || SendMessageW(list, ADD, 0, (LPARAM)L"One") != 0 ||
        SendMessageW(list, ADD, 0, (LPARAM)L"Two") != 1 ||
        SendMessageW(list, SELECT, 1, -1) ||
        SendMessageW(list, SELECTION, 2, (LPARAM)indices) != 2 ||
        indices[0] || indices[1] != 1 || indices[2] != 99 || !DestroyWindow(list))
        ExitProcess(174);
}

static void hierarchy(HANDLE window, const WNDCLASSEXW *wc) {
    enum { GA_PARENT = 1, GA_ROOT = 2, GA_ROOTOWNER = 3, GW_OWNER = 4, GW_CHILD = 5 };
    HANDLE desktop = GetDesktopWindow();
    if (!desktop || desktop == window || GetDesktopWindow() != desktop) ExitProcess(100);
    class_name(desktop, L"#32769", 101);
    class_name(window, wc->name, 103);
    if (!IsWindowEnabled(window) || IsZoomed(window) || IsIconic(window)) ExitProcess(105);
    if (GetAncestor(window, GA_PARENT) != desktop || GetAncestor(window, GA_ROOT) != window ||
        GetAncestor(window, GA_ROOTOWNER) != window || GetWindow(window, GW_OWNER))
        ExitProcess(106);
    if (GetAncestor(window, 4) || GetLastError() != 87) ExitProcess(107);
    if (GetAncestor((HANDLE)-1, GA_ROOT) || GetLastError() != 1400) ExitProcess(123);
    if (GetWindow(window, 7) || GetLastError() != 87) ExitProcess(108);

    static WNDCLASSEXW child_class;
    child_class.size = sizeof(child_class);
    child_class.instance = wc->instance;
    child_class.proc = child_proc;
    child_class.name = L"WXEArm64Child";
    if (!RegisterClassExW(&child_class)) ExitProcess(109);
    // WS_CHILD | WS_DISABLED, deliberately hidden.
    HANDLE child = CreateWindowExW(0, child_class.name, L"", 0x48000000, 4, 4, 20, 20,
                                   window, (HANDLE)31, wc->instance, 0);
    if (!child || child == window) ExitProcess(110);
    class_name(child, child_class.name, 111);
    if (IsWindowEnabled(child) || IsZoomed(child) || IsIconic(child)) ExitProcess(113);
    if (!IsChild(window, child) || IsChild(child, window) || IsChild(window, window))
        ExitProcess(114);
    if (GetAncestor(child, GA_PARENT) != window || GetAncestor(child, GA_ROOT) != window ||
        GetAncestor(child, GA_ROOTOWNER) != window) ExitProcess(115);
    if (GetWindow(window, GW_CHILD) != child || GetTopWindow(window) != child ||
        GetTopWindow(child)) ExitProcess(116);
    // Focus can belong to another application. A disabled child cannot own it.
    if (GetForegroundWindow() == child) ExitProcess(117);
    placement(child);
    if (!DestroyWindow(child) || GetWindow(window, GW_CHILD) || GetTopWindow(window) ||
        IsChild(window, child)) ExitProcess(118);

    HANDLE label = CreateWindowExW(0, L"STATIC", L"label", 0x40000000, 4, 4, 20, 20,
                                   window, (HANDLE)32, wc->instance, 0);
    if (!label || !IsChild(window, label) || GetAncestor(label, GA_ROOT) != window)
        ExitProcess(119);
    class_name(label, L"Static", 120);
    HANDLE tip = CreateWindowExW(8, L"tooltips_class32", 0, 0x80000001, 0, 0, 0, 0,
                                 label, 0, wc->instance, 0);
    if (!tip || !IsWindow(tip) || IsChild(label, tip)) ExitProcess(155);
    if (!DestroyWindow(label) || IsChild(window, label)) ExitProcess(122);
    if (IsWindow(tip)) ExitProcess(156);
}

IMPORT DWORD MsgWaitForMultipleObjectsEx(DWORD, const HANDLE *, DWORD, DWORD, DWORD);
IMPORT DWORD MsgWaitForMultipleObjects(DWORD, const HANDLE *, int, DWORD, DWORD);
IMPORT int PeekMessageW(MSG *, HANDLE, DWORD, DWORD, DWORD);
IMPORT HANDLE CreateEventW(void *, int, int, const WCHAR *);
IMPORT int SetEvent(HANDLE);

static void message_waits(void) {
    enum { POST = 8, TIMER_INPUT = 16, AVAILABLE = 4, TIMEOUT = 258 };
    HANDLE event = CreateEventW(0, 0, 1, 0);
    MSG msg;
    if (!event || !PostMessageW(0, WM_POSTED, REQUEST, 0)) ExitProcess(151);
    // The signalled auto-reset event wins before the posted message.
    if (MsgWaitForMultipleObjects(1, &event, 0, 0, POST) != 0 ||
        MsgWaitForMultipleObjectsEx(1, &event, 0, TIMER_INPUT, 0) != TIMEOUT ||
        MsgWaitForMultipleObjectsEx(1, &event, 0, POST, 0) != 1) ExitProcess(152);
    // The wait observes the message but leaves it in the queue.
    if (MsgWaitForMultipleObjectsEx(0, 0, 0, POST, 0) != TIMEOUT ||
        MsgWaitForMultipleObjectsEx(0, 0, 0, POST, AVAILABLE) != 0 ||
        !PeekMessageW(&msg, (HANDLE)-1, WM_POSTED, WM_POSTED, 1) || msg.w != REQUEST ||
        MsgWaitForMultipleObjectsEx(0, 0, 0, POST, AVAILABLE) != TIMEOUT) ExitProcess(153);
    if (MsgWaitForMultipleObjectsEx(1, 0, 0, POST, 0) != 0xffffffffu ||
        GetLastError() != 87 || !CloseHandle(event)) ExitProcess(154);
}

static void wait_all_input(void) {
    enum { POST = 8, ALL = 1, AVAILABLE = 4, TIMEOUT = 258 };
    HANDLE pair[] = {CreateEventW(0, 0, 1, 0), CreateEventW(0, 0, 0, 0)};
    MSG msg;
    // A partial handle set must leave both the input and first event ready.
    if (!pair[0] || !pair[1] || !PostMessageW(0, WM_POSTED, REQUEST, 0) ||
        MsgWaitForMultipleObjectsEx(2, pair, 5, POST, ALL) != TIMEOUT) ExitProcess(161);
    if (!SetEvent(pair[1]) || MsgWaitForMultipleObjects(2, pair, 1, 0, POST) != 0 ||
        WaitForSingleObject(pair[0], 0) != TIMEOUT ||
        WaitForSingleObject(pair[1], 0) != TIMEOUT) ExitProcess(162);
    // Already observed input requires MWMO_INPUTAVAILABLE. Both events
    // must survive the first timeout, and the message must remain queued.
    if (!SetEvent(pair[0]) || !SetEvent(pair[1]) ||
        MsgWaitForMultipleObjectsEx(2, pair, 0, POST, ALL) != TIMEOUT ||
        MsgWaitForMultipleObjectsEx(2, pair, 0, POST, ALL | AVAILABLE) != 0 ||
        !PeekMessageW(&msg, (HANDLE)-1, WM_POSTED, WM_POSTED, 1) ||
        msg.w != REQUEST) ExitProcess(163);
    if (!SetEvent(pair[0]) || !SetEvent(pair[1]) ||
        MsgWaitForMultipleObjectsEx(2, pair, 5, POST, ALL | AVAILABLE) != TIMEOUT ||
        !PostMessageW(0, WM_POSTED, REQUEST, 0) ||
        MsgWaitForMultipleObjectsEx(2, pair, 0, POST, ALL) != 0 ||
        !PeekMessageW(&msg, (HANDLE)-1, WM_POSTED, WM_POSTED, 1) ||
        !CloseHandle(pair[0]) || !CloseHandle(pair[1])) ExitProcess(164);
}

void mainCRTStartup(void) {
    message_waits();
    wait_all_input();
    static WNDCLASSEXW wc;
    owner = GetCurrentThreadId();
    wc.size = sizeof(wc);
    wc.proc = procedure;
    wc.instance = GetModuleHandleW(0);
    wc.name = L"WXEArm64Window";
    if (!owner || !wc.instance || !RegisterClassExW(&wc)) ExitProcess(75);
    HANDLE hwnd = CreateWindowExW(0, wc.name, L"WXE ARM64", 0x00cf0000,
                                  60, 80, 320, 160, 0, 0, wc.instance, 0);
    if (!hwnd) ExitProcess(76);
    root_move = root_size = 0;
    RECT before, after;
    if (!GetWindowRect(hwnd, &before) || !MoveWindow(hwnd, 105, 121, 370, 210, 1) ||
        !GetWindowRect(hwnd, &after) || after.left == before.left || after.top == before.top ||
        after.right - after.left == before.right - before.left ||
        root_move != 1 || root_size != 1) ExitProcess(133);
    hierarchy(hwnd, &wc);
    list_boxes(hwnd, wc.instance);
    clipboard(hwnd);
    DWORD init[] = {8, 0x20};
    WPARAM ref = 0;
    if (!InitCommonControlsEx(init) || !SetWindowSubclass(hwnd, intercept, REQUEST, REQUEST + 1)
        || !GetWindowSubclass(hwnd, intercept, REQUEST, &ref) || ref != REQUEST + 1)
        ExitProcess(85);
    ShowWindow(hwnd, 5);
    if (!UpdateWindow(hwnd)) ExitProcess(77);
    if (SetTimer(hwnd, TIMER, 25, 0) != TIMER) ExitProcess(78);
    HANDLE thread = CreateThread(0, 0, worker, hwnd, 0, 0);
    if (!thread) ExitProcess(79);

    MSG msg;
    for (;;) {
        int result = GetMessageW(&msg, 0, 0, 0);
        if (result < 0) ExitProcess(80);
        if (!result) break;
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    if (msg.message != 0x12 || msg.w != 42 || destroyed != 1 ||
        !painted || !ticks || sent != 1 || posted != 1) ExitProcess(81);
    DWORD code = 0;
    if (WaitForSingleObject(thread, 5000) || !GetExitCodeThread(thread, &code) ||
        code != 42 || !CloseHandle(thread)) ExitProcess(82);
    ExitProcess(42);
}
