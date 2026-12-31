// SPDX-License-Identifier: MIT
// A camera that reads only raw input: the window hides its pointer and clips
// it to one pixel, and never calls SetCursorPos. The host moves the mouse
// right and then left by more than the desktop is wide. All of it must arrive
// as raw motion while the pointer rests. Without the clip it moves again.
#include <stdio.h>
#include <windows.h>

static int measuring, right, left, strayed, freed;
static POINT pin;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_INPUT && measuring) {
        RAWINPUT in;
        UINT size = sizeof in;
        if (GetRawInputData((HRAWINPUT)l, RID_INPUT, &in, &size, sizeof(RAWINPUTHEADER)) != (UINT)-1 &&
            in.header.dwType == RIM_TYPEMOUSE && !(in.data.mouse.usFlags & MOUSE_MOVE_ABSOLUTE)) {
            if (in.data.mouse.lLastX > 0) right += in.data.mouse.lLastX;
            else left -= in.data.mouse.lLastX;
        }
    }
    if (m == WM_MOUSEMOVE) {
        POINT p = {(short)LOWORD(l), (short)HIWORD(l)};
        ClientToScreen(h, &p);
        if (measuring) strayed |= p.x != pin.x || p.y != pin.y;
        else if (freed) freed |= p.x != pin.x ? 2 : 0;
    }
    return DefWindowProcA(h, m, w, l);
}

static void say(const char *what) {
    char line[128];
    POINT p = {-1, -1};
    GetCursorPos(&p);
    snprintf(line, sizeof line, "PINNED %s right %d left %d strayed %d at %ld,%ld\n", what, right, left, strayed,
             p.x, p.y);
    OutputDebugStringA(line);
}

static void pump(DWORD ms) {
    for (DWORD start = GetTickCount(); GetTickCount() - start < ms; Sleep(2)) {
        MSG m;
        while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m);
    }
}

int main(void) {
    WNDCLASSA c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleA(NULL), .lpszClassName = "pinned"};
    if (!RegisterClassA(&c)) return 1;
    HWND h = CreateWindowA("pinned", "pinned", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 80, 640, 480, NULL, NULL,
                           c.hInstance, NULL);
    if (!h) return 2;
    for (int i = 0; i < 3000 && GetFocus() != h; ++i) pump(10);
    pump(1000);
    if (GetFocus() != h) return 3;

    RECT r;
    GetClientRect(h, &r);
    pin = (POINT){r.right / 2, r.bottom / 2};
    ClientToScreen(h, &pin);
    RECT clip = {pin.x, pin.y, pin.x + 1, pin.y + 1};
    RAWINPUTDEVICE mouse = {1, 2, 0, NULL};
    SetCursor(NULL);
    if (!RegisterRawInputDevices(&mouse, 1, sizeof mouse)) return 4;
    if (!ClipCursor(&clip)) return 5;
    const int span = 2 * GetSystemMetrics(SM_CXSCREEN);

    measuring = 1;
    say("ready");
    for (int i = 0; i < 200 && right < span; ++i) pump(50);
    say("halfway");
    for (int i = 0; i < 200 && left < span; ++i) pump(50);
    pump(200);
    say("measured");
    measuring = 0;
    POINT p;
    int status = (right < span) * 16 | (left < span) * 32 | strayed * 64;
    if (!GetCursorPos(&p) || p.x != pin.x || p.y != pin.y) status |= 64;

    mouse.dwFlags = RIDEV_REMOVE;
    if (!RegisterRawInputDevices(&mouse, 1, sizeof mouse) || !ClipCursor(NULL)) return 6;
    SetCursor(LoadCursorA(NULL, (LPCSTR)IDC_ARROW));
    pump(200);
    freed = 1;
    say("released");
    for (int i = 0; i < 100 && freed == 1; ++i) pump(50);
    if (freed == 1) status |= 128;
    say(status ? "FAILED" : "OK");
    return status;
}
