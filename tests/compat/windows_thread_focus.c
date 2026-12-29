// SPDX-License-Identifier: MIT
// Send a single K at each marker. Only the owner pumps during key delivery.
#include <windows.h>
#define CHECK(x) do { if (!(x)) ExitProcess(256 + __LINE__); } while (0)

static HANDLE ready, delivered;
static DWORD owner;
static HWND popup, second;

static DWORD WINAPI observe(void *arg) {
    HWND h = arg;
    DWORD self = GetCurrentThreadId();
    MSG m;
    PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    CHECK(!GetActiveWindow() && !GetFocus());
    CHECK(AttachThreadInput(self, owner, TRUE));
    CHECK(GetActiveWindow() == popup);
    HWND focus = GetFocus();
    CHECK(!focus || focus == h);
    DWORD mask = !focus;
    CHECK(SetEvent(ready));
    CHECK(WaitForSingleObject(delivered, 15000) == WAIT_OBJECT_0);
    CHECK(GetActiveWindow() == popup);
    focus = GetFocus();
    CHECK(!focus || focus == second || focus == h);
    if (!focus) mask |= 2;
    else if (focus != second) mask |= 4;
    CHECK(AttachThreadInput(owner, self, FALSE));
    CHECK(!GetActiveWindow() && !GetFocus());
    return mask;
}

#ifndef FOCUS_SWITCH
static unsigned key(HWND h, const char *marker) {
    CHECK(GetActiveWindow() == popup);
    CHECK(GetFocus() == h);
    OutputDebugStringA(marker);
    DWORD start = GetTickCount();
    unsigned seen = 0, parent = 0;
    while (seen < 2) {
        MSG m;
        CHECK(GetTickCount() - start < 12000);
        if (!PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            Sleep(5);
            continue;
        }
        if ((m.message == WM_KEYDOWN || m.message == WM_KEYUP) && m.wParam == 'K') {
            CHECK(m.message == (seen ? WM_KEYUP : WM_KEYDOWN));
            CHECK(m.hwnd == h || m.hwnd == popup);
            if (m.hwnd != h) parent |= 1u << seen;
            ++seen;
        }
        DispatchMessageW(&m);
    }
    CHECK(GetFocus() == h);
    return parent;
}
#endif

#ifdef FOCUS_KEYS
// Keep pumping after the first K even if the expected down message is absent.
static unsigned keys(HWND edit) {
    WCHAR text[16];
    CHECK(GetActiveWindow() == popup && GetFocus() == edit);
    CHECK(GetWindowTextW(edit, text, 16) == 0);
    OutputDebugStringA("FOCUS_KEYS\n");
    DWORD start = GetTickCount(), first = 0;
    unsigned count = 0, mask = 0;
    do {
        MSG m;
        CHECK(GetTickCount() - start < 12000);
        if (!PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            Sleep(5);
            continue;
        }
        if ((m.message == WM_KEYDOWN || m.message == WM_KEYUP) && m.wParam == 'K') {
            if (!count) first = GetTickCount();
            CHECK(m.hwnd == edit || m.hwnd == popup);
            if (m.hwnd != edit) mask |= 1;
            if (m.message == WM_KEYDOWN) {
                OutputDebugStringA(m.hwnd == edit ? "DOWN_EDIT\n" : "DOWN_POPUP\n");
                if (count != 0) mask |= 2;
            } else {
                OutputDebugStringA(m.hwnd == edit ? "UP_EDIT\n" : "UP_POPUP\n");
                if (count != 1) mask |= 2;
            }
            ++count;
        }
        if (m.message == WM_CHAR) {
            if (m.wParam != 'k') OutputDebugStringA("CHAR_OTHER_VALUE\n");
            else if (m.hwnd == edit) OutputDebugStringA("CHAR_EDIT\n");
            else if (m.hwnd == popup) OutputDebugStringA("CHAR_POPUP\n");
            else OutputDebugStringA("CHAR_OTHER_TARGET\n");
        }
#ifdef FOCUS_TRANSLATE
        TranslateMessage(&m);
#endif
        DispatchMessageW(&m);
    } while (!count || GetTickCount() - first < 750);
    CHECK(GetFocus() == edit);
    int n = GetWindowTextW(edit, text, 16);
    if (n == 1 && text[0] == 'k' && !text[1]) OutputDebugStringA("EDIT_LOWER_K\n");
    else if (!n) OutputDebugStringA("EDIT_EMPTY\n");
    else OutputDebugStringA("EDIT_OTHER\n");
    return mask | (count != 2 ? 4 : 0);
}
#endif

int main(void) {
    owner = GetCurrentThreadId();
    WNDCLASSW cls = {.lpfnWndProc = DefWindowProcW, .hInstance = GetModuleHandleW(NULL),
                     .lpszClassName = L"QueueFocus"};
    CHECK(RegisterClassW(&cls));
    HWND h = CreateWindowExW(0, cls.lpszClassName, L"Focus", WS_POPUP,
                             80, 96, 240, 160, NULL, NULL, cls.hInstance, NULL);
    CHECK(h);
    popup = h;
    ShowWindow(h, SW_SHOW);
    DWORD start = GetTickCount();
    do {
        MSG m;
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(10);
    } while (GetTickCount() - start < 500);
#ifdef FOCUS_EDIT
    HWND target = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE,
                                  10, 10, 200, 30, h, NULL, cls.hInstance, NULL);
    CHECK(target && GetParent(target) == h);
#else
    HWND target = h;
#endif
#ifdef FOCUS_SWITCH
    second = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE,
                             10, 60, 200, 30, h, NULL, cls.hInstance, NULL);
    CHECK(second && second != target && GetParent(second) == h);
#else
    second = target;
#endif
    SetActiveWindow(h);
    SetFocus(target);
#ifdef FOCUS_KEYS
    unsigned result = keys(target);
    CHECK(DestroyWindow(h));
    return (int)result;
#endif
#ifdef FOCUS_SWITCH
    CHECK(GetActiveWindow() == h && GetFocus() == target);
    unsigned route = 0;
#else
    unsigned route = key(target, "FOCUS_BEFORE\n") << 2;
#endif
    ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    delivered = CreateEventW(NULL, FALSE, FALSE, NULL);
    CHECK(ready && delivered);
    HANDLE thread = CreateThread(NULL, 0, observe, target, 0, NULL);
    CHECK(thread && WaitForSingleObject(ready, 15000) == WAIT_OBJECT_0);
#ifdef FOCUS_SWITCH
    CHECK(GetActiveWindow() == h && GetFocus() == target);
    SetFocus(second);
    CHECK(GetActiveWindow() == h && GetFocus() == second);
#else
    route |= key(target, "FOCUS_ATTACHED\n") << 4;
#endif
    CHECK(SetEvent(delivered));
    CHECK(WaitForSingleObject(thread, 15000) == WAIT_OBJECT_0);
    DWORD mask;
    CHECK(GetExitCodeThread(thread, &mask) && mask <= (second == target ? 3u : 5u));
#ifdef FOCUS_SWITCH
    CHECK(GetActiveWindow() == h && GetFocus() == second);
#else
    route |= key(target, "FOCUS_AFTER\n") << 6;
#endif
    CHECK(CloseHandle(thread) && CloseHandle(ready) && CloseHandle(delivered));
    CHECK(DestroyWindow(h));
    return (int)(mask | route);
}
