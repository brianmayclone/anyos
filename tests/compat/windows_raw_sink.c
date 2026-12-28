// SPDX-License-Identifier: MIT
// A hidden window on a thread of its own receives the keys of the program,
// as input libraries of games ask for (RIDEV_INPUTSINK). Press A after
// SINK_READY. Exits with 0 or a line number.
#include <windows.h>
#include <stdio.h>
#define CHECK(x) do { if (!(x)) { printf("line %d, error %lu\n", __LINE__, GetLastError()); fflush(stdout); ExitProcess(__LINE__); } } while (0)
static volatile LONG ready, down, up;
static LRESULT CALLBACK sink(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_INPUT) {
        RAWINPUT in;
        UINT size = sizeof in;
        CHECK(GetRawInputData((HRAWINPUT)l, RID_INPUT, &in, &size, sizeof(RAWINPUTHEADER)) != (UINT)-1);
        if (in.header.dwType == RIM_TYPEKEYBOARD && in.data.keyboard.VKey == 'A')
            InterlockedIncrement(in.data.keyboard.Flags & RI_KEY_BREAK ? &up : &down);
    }
    return DefWindowProcW(h, m, w, l);
}
static DWORD WINAPI worker(void *unused) {
    (void)unused;
    WNDCLASSW c = {.lpfnWndProc = sink, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"RawSink"};
    CHECK(RegisterClassW(&c));
    HWND h = CreateWindowExW(0, L"RawSink", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, c.hInstance, NULL);
    CHECK(h);
    RAWINPUTDEVICE d = {1, 6, RIDEV_INPUTSINK, h};
    CHECK(RegisterRawInputDevices(&d, 1, sizeof d));
    ready = 1;
    MSG m;
    while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m);
    return 0;
}
int main(void) {
    CloseHandle(CreateThread(NULL, 0, worker, NULL, 0, NULL));
    while (!ready) Sleep(1);
    WNDCLASSW c = {.lpfnWndProc = DefWindowProcW, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"RawFront"};
    CHECK(RegisterClassW(&c));
    CHECK(CreateWindowExW(0, L"RawFront", L"Raw input", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, 320, 160, NULL, NULL, c.hInstance, NULL));
    OutputDebugStringA("SINK_READY\n");
    const DWORD start = GetTickCount();
    while (!up && GetTickCount() - start < 60000) {
        MSG m;
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    }
    CHECK(down == 1 && up == 1);
    return 0;
}
