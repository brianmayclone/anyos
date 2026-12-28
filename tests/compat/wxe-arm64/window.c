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
static int intercepted;
static LRESULT intercept(HANDLE h, DWORD m, WPARAM w, LPARAM l, WPARAM id, WPARAM ref) {
    if (id != REQUEST || ref != REQUEST + 1) ExitProcess(83);
    if (m == WM_SENT) intercepted++;
    return DefSubclassProc(h, m, w, l);
}

static LRESULT procedure(HANDLE hwnd, DWORD message, WPARAM w, LPARAM l) {
    if (GetCurrentThreadId() != owner) ExitProcess(66);
    switch (message) {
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

void mainCRTStartup(void) {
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
