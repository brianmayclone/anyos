// SPDX-License-Identifier: MIT
// Compare native output at each marker. The first owner deliberately
// leaves its popup open on return or triggers an unhandled exception.
#include <windows.h>
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static HANDLE ready, finish;
static const WCHAR name[] = L"SiblingProbe";

static void pump(DWORD duration) {
    DWORD start = GetTickCount();
    do {
        MSG m;
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(10);
    } while (GetTickCount() - start < duration);
}

static HWND open_popup(int x) {
    HWND h = CreateWindowExW(0, name, name, WS_POPUP, x, 96, 240, 160,
                             NULL, NULL, GetModuleHandleW(NULL), NULL);
    CHECK(h);
    ShowWindow(h, SW_SHOW);
    pump(300);
    CHECK(IsWindowVisible(h));
    return h;
}

static void paint(HWND h, COLORREF color) {
    RECT area = {0, 0, 240, 160};
    HDC dc = GetDC(h);
    HBRUSH brush = CreateSolidBrush(color);
    CHECK(dc && brush && FillRect(dc, &area, brush));
    CHECK(ReleaseDC(h, dc) && DeleteObject(brush));
}

#ifdef SIBLING_TRAY
// Both threads use the same icon ID on different windows. The worker
// leaves its icon registered. The survivor modifies and removes its own.
static void notify(HWND h, DWORD op, DWORD argb) {
    NOTIFYICONDATAW data;
    for (unsigned i = 0; i < sizeof data; ++i) ((volatile BYTE *)&data)[i] = 0;
    data.cbSize = sizeof data;
    data.hWnd = h;
    data.uID = 17;
    if (op == NIM_DELETE) {
        CHECK(Shell_NotifyIconW(op, &data));
        return;
    }
    static const BYTE mask[32] = {0};
    DWORD color[256];
    for (unsigned i = 0; i < 256; ++i) color[i] = argb;
    data.uFlags = NIF_ICON;
#ifdef SIBLING_CLICK
    if (op == NIM_ADD) {
        data.uFlags |= NIF_MESSAGE;
        data.uCallbackMessage = WM_APP + 17;
    }
#endif
    data.hIcon = CreateIcon(NULL, 16, 16, 1, 32, mask, (BYTE *)color);
    CHECK(data.hIcon && Shell_NotifyIconW(op, &data));
    CHECK(DestroyIcon(data.hIcon));
#ifdef SIBLING_CLICK
    if (op == NIM_ADD) {
        data.uVersion = NOTIFYICON_VERSION_4;
        CHECK(Shell_NotifyIconW(NIM_SETVERSION, &data));
    }
#endif
}
#endif

static DWORD WINAPI owner(void *arg) {
    (void)arg;
    HWND h = open_popup(80);
    paint(h, RGB(200, 30, 50));
#ifdef SIBLING_TRAY
    notify(h, NIM_ADD, 0xffc81e32);
#endif
    CHECK(SetEvent(ready));
    CHECK(WaitForSingleObject(finish, 20000) == WAIT_OBJECT_0);
#ifdef SIBLING_RAISE
    OutputDebugStringA("SIBLING_RAISE\n");
    RaiseException(0xe0000042, 0, 0, NULL);
    ExitProcess(201);
#elif defined(SIBLING_DIVIDE)
    OutputDebugStringA("SIBLING_DIVIDE\n");
    // Execute x86 DIV rather than relying on undefined C division by zero.
    unsigned low = 5, high = 0;
    __asm__ volatile ("divl %%ecx" : "+a"(low), "+d"(high) : "c"(0) : "cc");
    ExitProcess(203);
#else
    return 37;
#endif
}

#ifdef SIBLING_CLICK
static void click(HWND window, const char *marker) {
    const UINT events[] = {WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT};
    DWORD start = GetTickCount();
    unsigned seen = 0;
    pump(500);
    OutputDebugStringA(marker);
    while (seen < 3) {
        MSG m;
        CHECK(GetTickCount() - start < 15000);
        if (!PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            Sleep(10);
        } else if (m.message == WM_APP + 17) {
            CHECK(m.hwnd == window && HIWORD(m.lParam) == 17);
            CHECK(LOWORD(m.lParam) == events[seen]);
            CHECK(LOWORD(m.wParam) != 0 && HIWORD(m.wParam) < 32);
            ++seen;
        } else DispatchMessageW(&m);
    }
}
#endif

static void capture(const char *marker) {
    pump(500);
    OutputDebugStringA(marker);
    pump(2500);
}

#ifdef SIBLING_DIVIDE
// Query the Windows exit status separately from the native launcher.
static int parent(void) {
    WCHAR path[MAX_PATH], line[] = L"probe.exe";
    STARTUPINFOW startup = {.cb = sizeof startup};
    PROCESS_INFORMATION process;
    DWORD length = GetModuleFileNameW(NULL, path, MAX_PATH);
    CHECK(length && length < MAX_PATH);
    CHECK(CreateProcessW(path, line, NULL, NULL, FALSE, 0, NULL, NULL, &startup, &process));
    CHECK(WaitForSingleObject(process.hProcess, 30000) == WAIT_OBJECT_0);
    DWORD code;
    CHECK(GetExitCodeProcess(process.hProcess, &code));
    CHECK(CloseHandle(process.hThread) && CloseHandle(process.hProcess));
    if (code != EXCEPTION_INT_DIVIDE_BY_ZERO) {
        return code == 136 ? 205 : 204;
    }
    return 0;
}
#endif

int main(void) {
#ifdef SIBLING_DIVIDE
    const WCHAR *line = GetCommandLineW();
    while (*line) {
        if (line[0] == ' ' && line[1] == '+' && !line[2]) return parent();
        ++line;
    }
#endif
    WNDCLASSW cls = {.lpfnWndProc = DefWindowProcW, .hInstance = GetModuleHandleW(NULL),
                     .lpszClassName = name};
    CHECK(RegisterClassW(&cls));
    ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    finish = CreateEventW(NULL, FALSE, FALSE, NULL);
    CHECK(ready && finish);
    HANDLE thread = CreateThread(NULL, 0, owner, NULL, 0, NULL);
    CHECK(thread && WaitForSingleObject(ready, 15000) == WAIT_OBJECT_0);
    HWND h = open_popup(400);
    paint(h, RGB(30, 190, 60));
#ifdef SIBLING_TRAY
    notify(h, NIM_ADD, 0xff1ebe3c);
#endif
    capture("SIBLING_BOTH\n");
    CHECK(SetEvent(finish));
    CHECK(WaitForSingleObject(thread, 10000) == WAIT_OBJECT_0);
#if defined(SIBLING_RAISE) || defined(SIBLING_DIVIDE)
    // A worker-only exit is distinguishable from termination of the process.
    capture("SIBLING_SURVIVED\n");
    return 202;
#else
    DWORD code;
    CHECK(GetExitCodeThread(thread, &code) && code == 37);
    CHECK(CloseHandle(thread) && CloseHandle(ready) && CloseHandle(finish));
#ifdef SIBLING_CLICK
    click(h, "SIBLING_ALONE\n");
#else
    capture("SIBLING_ALONE\n");
#endif
    CHECK(IsWindowVisible(h) && GetWindowThreadProcessId(h, NULL) == GetCurrentThreadId());
    paint(h, RGB(40, 90, 210));
#ifdef SIBLING_TRAY
    notify(h, NIM_MODIFY, 0xff285ad2);
#endif
#ifdef SIBLING_CLICK
    click(h, "SIBLING_REPAINT\n");
#else
    capture("SIBLING_REPAINT\n");
#endif
#ifdef SIBLING_TRAY
    notify(h, NIM_DELETE, 0);
#endif
    CHECK(DestroyWindow(h));
    capture("SIBLING_DONE\n");
    return 0;
#endif
}
