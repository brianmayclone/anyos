// SPDX-License-Identifier: MIT
// RIDEV_NOLEGACY: keys and mouse arrive as WM_INPUT alone, as games ask for.
// After RAW_ONLY keys: press A and Alt. After RAW_ONLY mouse: move the
// pointer over the window and click. After RAW_ONLY both: press B, which
// arrives in both ways again. Exits with 0 or a line number.
#include <windows.h>
#include <stdio.h>
#define CHECK(x) do { if (!(x)) { char t[80]; wsprintfA(t, "RAW_ONLY line %d, error %d\n", __LINE__, (int)GetLastError()); \
    OutputDebugStringA(t); ExitProcess(__LINE__); } } while (0)
static int raw_down[256], raw_up[256], legacy_keys, legacy_mouse, moves, clicks, held;
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_INPUT) {
        RAWINPUT in;
        UINT size = sizeof in;
        CHECK(GetRawInputData((HRAWINPUT)l, RID_INPUT, &in, &size, sizeof(RAWINPUTHEADER)) != (UINT)-1);
        if (in.header.dwType == RIM_TYPEKEYBOARD) {
            const BYTE key = (BYTE)in.data.keyboard.VKey;
            ++(in.data.keyboard.Flags & RI_KEY_BREAK ? raw_up : raw_down)[key];
        } else {
            moves += in.data.mouse.lLastX || in.data.mouse.lLastY;
            clicks += !!(in.data.mouse.usButtonFlags & RI_MOUSE_LEFT_BUTTON_UP);
        }
    }
    legacy_keys += m >= WM_KEYFIRST && m <= WM_KEYLAST;
    legacy_mouse += m >= WM_MOUSEFIRST && m <= WM_MOUSELAST;
    return DefWindowProcW(h, m, w, l);
}
static void pump_until(const int *a, const int *b) {
    const DWORD start = GetTickCount();
    MSG m;
    while ((!*a || !*b) && GetTickCount() - start < 40000) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) TranslateMessage(&m), DispatchMessageW(&m);
        held |= GetAsyncKeyState('A') < 0;
        Sleep(2);
    }
    CHECK(*a && *b);
    // A legacy message of the same sample would follow at once.
    for (int i = 0; i < 20; ++i, Sleep(5))
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) TranslateMessage(&m), DispatchMessageW(&m);
}
static int registers(USHORT usage, DWORD flags) {
    const RAWINPUTDEVICE d = {1, usage, flags, NULL};
    SetLastError(0);
    return RegisterRawInputDevices(&d, 1, sizeof d);
}
int main(void) {
    const WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"RawOnly"};
    CHECK(RegisterClassW(&c));
    CHECK(CreateWindowExW(0, L"RawOnly", L"Raw input only", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, 600, 400, NULL, NULL,
                          c.hInstance, NULL));
    CHECK(registers(6, RIDEV_NOLEGACY | RIDEV_APPKEYS | RIDEV_NOHOTKEYS));
    RAWINPUTDEVICE got[2];
    UINT n = 2;
    CHECK(GetRegisteredRawInputDevices(got, &n, sizeof *got) == 1 && got[0].dwFlags == (RIDEV_NOLEGACY | RIDEV_APPKEYS | RIDEV_NOHOTKEYS));
    // Flags that need RIDEV_NOLEGACY, or another device.
    CHECK(!registers(2, RIDEV_CAPTUREMOUSE) && GetLastError() == ERROR_INVALID_FLAGS);
    CHECK(!registers(6, RIDEV_APPKEYS) && GetLastError() == ERROR_INVALID_FLAGS);
    CHECK(!registers(4, RIDEV_NOLEGACY) && GetLastError() == ERROR_INVALID_PARAMETER);
    CHECK(registers(6, RIDEV_NOHOTKEYS));
    CHECK(registers(6, RIDEV_NOLEGACY));
    OutputDebugStringA("RAW_ONLY keys\n");
    pump_until(&raw_up['A'], &raw_up[VK_MENU]);
    CHECK(raw_down['A'] && raw_down[VK_MENU] && held && !legacy_keys);
    legacy_mouse = 0;
    CHECK(registers(2, RIDEV_NOLEGACY | RIDEV_CAPTUREMOUSE));
    MSG m; // What came before the registration
    while (PeekMessageW(&m, NULL, WM_MOUSEFIRST, WM_MOUSELAST, PM_REMOVE)) {}
    legacy_mouse = 0;
    OutputDebugStringA("RAW_ONLY mouse\n");
    pump_until(&moves, &clicks);
    CHECK(!legacy_mouse);
    CHECK(registers(6, 0));
    OutputDebugStringA("RAW_ONLY both\n");
    pump_until(&raw_up['B'], &legacy_keys);
    CHECK(raw_down['B'] && legacy_keys >= 3); // Down, character and up
    OutputDebugStringA("RAW_ONLY PASS\n");
    return 0;
}
