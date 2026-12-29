// SPDX-License-Identifier: MIT
// Send a single K at each marker. Only the owner pumps during key delivery.
#include <windows.h>
#define CHECK(x) do { if (!(x)) ExitProcess(256 + __LINE__); } while (0)

static HANDLE ready, delivered;
static DWORD owner;
static HWND popup;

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
    CHECK(!focus || focus == h);
    if (!focus) mask |= 2;
    CHECK(AttachThreadInput(owner, self, FALSE));
    CHECK(!GetActiveWindow() && !GetFocus());
    return mask;
}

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
    SetActiveWindow(h);
    SetFocus(target);
    unsigned route = key(target, "FOCUS_BEFORE\n") << 2;
    ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    delivered = CreateEventW(NULL, FALSE, FALSE, NULL);
    CHECK(ready && delivered);
    HANDLE thread = CreateThread(NULL, 0, observe, target, 0, NULL);
    CHECK(thread && WaitForSingleObject(ready, 15000) == WAIT_OBJECT_0);
    route |= key(target, "FOCUS_ATTACHED\n") << 4;
    CHECK(SetEvent(delivered));
    CHECK(WaitForSingleObject(thread, 15000) == WAIT_OBJECT_0);
    DWORD mask;
    CHECK(GetExitCodeThread(thread, &mask) && mask <= 3);
    route |= key(target, "FOCUS_AFTER\n") << 6;
    CHECK(CloseHandle(thread) && CloseHandle(ready) && CloseHandle(delivered));
    CHECK(DestroyWindow(h));
    return (int)(mask | route);
}
