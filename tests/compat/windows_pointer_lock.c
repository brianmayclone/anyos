// SPDX-License-Identifier: MIT
// A window that hides, clips and recenters its pointer, as games with a free
// camera do. Moving the mouse right by more than the desktop is wide must
// keep arriving, both as raw motion and relative to the center.
// Default and TEST_FOCUS use relative motion. HIDDEN_ONLY tests a hidden
// pointer without clipping, either stationary or with absolute MOTION.
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport)
typedef struct { U style; H (*proc)(H, U, H, H); int a, b; H inst, icon, cursor, brush; const W *menu, *name; } Class;
typedef struct { H h; U m; H w, l; U time; int x, y; } Msg;
typedef struct { W page, usage; U flags; H target; } Device;
API H GetModuleHandleA(const char *);
API __declspec(noreturn) void ExitProcess(U);
API void Sleep(U);
API U GetTickCount(void);
API void OutputDebugStringA(const char *);
API int wsprintfA(char *, const char *, ...);
API W RegisterClassW(const Class *);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, const void *);
API H DefWindowProcW(H, U, H, H);
API int PeekMessageW(Msg *, H, U, U, U);
API H DispatchMessageW(const Msg *);
API int ShowCursor(int);
API int GetClipCursor(int *);
API int ClipCursor(const int *);
API int SetCursorPos(int, int);
API int GetCursorPos(int *);
API int GetClientRect(H, int *);
API int ClientToScreen(H, int *);
API int GetSystemMetrics(int);
API int RegisterRawInputDevices(const Device *, U, U);
API U GetRawInputData(H, U, void *, U *, U);

static void pump(U ms) {
    for (U end = GetTickCount() + ms; (int)(GetTickCount() - end) < 0; Sleep(2)) {
        Msg m;
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
    }
}

#ifdef HIDDEN_ONLY
// WXE keeps the desktop pointer in place. Move only on the MOTION prompts.
API H GetFocus(void);
API H GetCapture(void);

static int at(const char *phase, const int *expected) {
    char line[128];
    int p[2];
    if (!GetCursorPos(p)) return 0;
    wsprintfA(line, "POINTER_HIDDEN %s at %d,%d expected %d,%d\n", phase, p[0], p[1], expected[0], expected[1]);
    OutputDebugStringA(line);
    return p[0] == expected[0] && p[1] == expected[1];
}

#ifdef MOTION
// One absolute move per prompt, to (410,310), (420,310), then (430,310).
// The first sample seeds raw input before the first virtual recenter.
static int samples, moves, dx, dy, mouse[2];
static H observe(H h, U m, H w, H l) {
    if (m == 0xff) {
        U data[12], size = sizeof data;
        if (GetRawInputData(l, 0x10000003, data, &size, 24) == 48 && data[0] == 0) {
            ++samples;
            dx += (int)data[9];
            dy += (int)data[10];
        }
    } else if (m == 0x200) {
        mouse[0] = (int16_t)l;
        mouse[1] = (int16_t)(l >> 16);
        if (ClientToScreen(h, mouse)) ++moves;
    }
    return DefWindowProcW(h, m, w, l);
}
static int sample(const char *prompt) {
    samples = moves = dx = dy = 0;
    OutputDebugStringA(prompt);
    U start = GetTickCount();
    while ((!samples || !moves) && GetTickCount() - start < 12000) pump(10);
    pump(50);
    char line[128];
    wsprintfA(line, "POINTER_MOTION raw %d,%d move %d,%d counts %d,%d\n", dx, dy, mouse[0], mouse[1], samples, moves);
    OutputDebugStringA(line);
    return samples && moves;
}
#endif

void mainCRTStartup(void) {
    static const W name[] = {'h','i','d','e',0};
    Class c = {.proc = DefWindowProcW, .inst = GetModuleHandleA(0), .name = name};
#ifdef MOTION
    c.proc = observe;
#endif
    if (!RegisterClassW(&c)) ExitProcess(1);
    H h = CreateWindowExW(0, name, name, 0x10cf0000, 100, 80, 640, 480, 0, 0, c.inst, 0);
    if (!h) ExitProcess(2);
    pump(1000);
    if (GetFocus() != h || GetCapture()) ExitProcess(3);
#ifdef MOTION
    Device d = {1, 2, 0, h};
    if (!RegisterRawInputDevices(&d, 1, sizeof d)) ExitProcess(7);
    if (!sample("POINTER_MOTION base\n") || !at("base", mouse)) ExitProcess(9);
#endif
    int r[4], original[2];
    if (!GetClientRect(h, r) || r[2] < 8 || r[3] < 8 || !GetCursorPos(original)) ExitProcess(4);
    int target[2] = {r[2] / 2, r[3] / 2};
    if (!ClientToScreen(h, target)) ExitProcess(5);
    // Both axes must change, even on a desktop reporting its center by default.
    if (target[0] == original[0]) target[0] += r[2] / 4;
    if (target[1] == original[1]) target[1] += r[3] / 4;
    if (ShowCursor(0) != -1) ExitProcess(6);
    U status = 0;
    if (!SetCursorPos(target[0], target[1])) status |= 8;
    if (!at("set", target)) status |= 16;
    pump(250);
    if (!at("idle", target)) status |= 32;
#ifdef MOTION
    int moved[2] = {target[0] + 10, target[1]};
    for (int step = 0; step < 2; ++step) {
        int arrived = sample(step ? "POINTER_MOTION step2\n" : "POINTER_MOTION step1\n");
        if (!arrived || dx != 10 || dy != 0) status |= 1u << step;
        if (!at("moved", moved) || !arrived || mouse[0] != moved[0] || mouse[1] != moved[1]) status |= 4;
        if (!SetCursorPos(target[0], target[1])) status |= 8;
        if (!at("centered", target)) status |= 16;
        original[0] += 10;
    }
#endif
    if (ShowCursor(1) != 0 || !at("shown", original)) status |= 64;
    pump(250);
    if (GetFocus() != h || GetCapture() || !at("restored", original)) status |= 128;
    ExitProcess(status);
}
#else
static int raw, arrivals, center[2], legacy;
#ifdef TEST_FOCUS
static int away, back, armed, free_position;
static H sibling, active, moved, measuring;
static int start_x;
#endif
static H proc(H h, U m, H w, H l) {
#ifdef TEST_FOCUS
    if (m == 6) {
        if ((W)w) active = h;
        else if (active == h) active = 0;
    }
    if (measuring && m == 0x200 && h == active && h == measuring) {
        int p[2] = {(int16_t)l, (int16_t)(l >> 16)};
        ClientToScreen(h, p);
        // The desktop pointer is near the middle. An inherited lock would
        // move the virtual pointer from the upper left by only 40 pixels.
        if (p[0] > 250 && p[1] > 200) {
            if (start_x < 0) start_x = p[0];
            else if (p[0] - start_x == (h == sibling ? -40 : 40)) {
                moved = h;
                measuring = 0;
            }
        }
    }
    if (armed && m == 6) { // WM_ACTIVATE
        if (!(W)w) {
            if (++away == 2) {
                int clip[4];
                if (!ClipCursor(0) || !GetClipCursor(clip) || clip[0] || clip[1] ||
                    clip[2] != GetSystemMetrics(0) || clip[3] != GetSystemMetrics(1))
                    ExitProcess(10);
                ShowCursor(1);
                center[0] = 0;
            }
            OutputDebugStringA(away == 1 ? "LOCK away\n" : "LOCK released\n");
        } else {
            if (away != ++back || raw || legacy) ExitProcess(11);
            OutputDebugStringA(back == 1 ? "LOCK back\n" : "LOCK free\n");
        }
    }
    // Reject even stationary messages while the terminal is in front.
    if (away != back && (m == 0xff || m == 0x200)) ExitProcess(13);
    if (armed && m == 0x200 && back == 2) {
        int p[2] = {(int16_t)l, (int16_t)(l >> 16)};
        ClientToScreen(h, p);
        static int start;
        if (!free_position) { start = p[0]; free_position = 1; }
        if (p[0] - start >= 60) free_position = 2;
    }
#endif
    if (m == 0xfe && w == 1) ++arrivals; // WM_INPUT_DEVICE_CHANGE
    if (m == 0xff) {
        U data[12], size = sizeof data;
        if (GetRawInputData(l, 0x10000003, data, &size, 24) == 48 && data[0] == 0) raw += (int)data[9];
    }
    if (m == 0x200 && center[0]) { // WM_MOUSEMOVE
        int p[2] = {(int16_t)l, (int16_t)(l >> 16)};
        ClientToScreen(h, p);
        if (p[0] != center[0] || p[1] != center[1]) {
            legacy += p[0] - center[0];
            SetCursorPos(center[0], center[1]);
        }
    }
    return DefWindowProcW(h, m, w, l);
}
static void say(const char *what) {
    char t[160];
    int p[2] = {-1, -1};
    GetCursorPos(p);
    wsprintfA(t, "POINTER_LOCK %s raw %d legacy %d at %d,%d center %d,%d\n", what, raw, legacy, p[0], p[1], center[0], center[1]);
    OutputDebugStringA(t);
}
void mainCRTStartup(void) {
    static const W name[] = {'l', 'o', 'c', 'k', 0};
    Class c = {.proc = proc, .inst = GetModuleHandleA(0), .name = name};
    if (!RegisterClassW(&c)) ExitProcess(1);
    H h = CreateWindowExW(0, name, name, 0x10cf0000, 100, 80, 640, 480, 0, 0, c.inst, 0);
    // A hidden helper that is newer than the window must not get the cursor.
    if (!h || !CreateWindowExW(0, name, 0, 0, 0, 0, 0, 0, 0, 0, c.inst, 0)) ExitProcess(2);
    Device d = {1, 2, 0x2000, h};
    if (!RegisterRawInputDevices(&d, 1, sizeof d)) ExitProcess(3);
    pump(2000);
    if (arrivals != 1) ExitProcess(4);
    say("ready");
    int r[4], o[2] = {0, 0};
    GetClientRect(h, r);
    ClientToScreen(h, o);
    int area[4] = {o[0], o[1], o[0] + r[2], o[1] + r[3]};
    while (ShowCursor(0) >= 0) {}
    if (!ClipCursor(area)) ExitProcess(5);
    center[0] = o[0] + r[2] / 2;
    center[1] = o[1] + r[3] / 2;
    // Games center the pointer at once. The visible one could leave otherwise.
    if (!SetCursorPos(center[0], center[1])) ExitProcess(8);
    raw = 0;
#ifdef TEST_FOCUS
    int clip[4];
    if (!GetClipCursor(clip)) ExitProcess(9);
    for (int i = 0; i < 4; ++i) if (clip[i] != area[i]) ExitProcess(9);
    armed = 1;
    say("armed");
    for (int i = 0; i < 200 && raw < 2400; ++i) pump(100);
    pump(350);
    say("returned");
    int returned[2];
    if (back != 1 || raw != 2400 || legacy != 2400 || !GetCursorPos(returned) ||
        returned[0] != center[0] || returned[1] != center[1]) ExitProcess(7);
    raw = legacy = 0;
    say("switch");
    for (int i = 0; i < 200 && free_position != 2; ++i) pump(100);
    if (free_position != 2) ExitProcess(12);
    armed = 0;
    H owner = h;
    while (ShowCursor(0) >= 0) {}
    if (!ClipCursor(area) || !SetCursorPos(area[0] + 5, area[1] + 7)) ExitProcess(14);
    say("rearmed");
    sibling = CreateWindowExW(0, name, L"second", 0x10cf0000, 100, 80, 640, 480, 0, 0, c.inst, 0);
    if (!sibling || sibling == owner) ExitProcess(15);
    for (int i = 0; i < 80 && active != sibling; ++i) pump(100);
    if (active != sibling) ExitProcess(16);
    measuring = sibling;
    start_x = -1;
    OutputDebugStringA("LOCK second\n");
    for (int i = 0; i < 80 && moved != sibling; ++i) pump(100);
    if (moved != sibling || !ClipCursor(0)) ExitProcess(17);
    OutputDebugStringA("LOCK second released\n");
    for (int i = 0; i < 80 && active != owner; ++i) pump(100);
    if (active != owner) ExitProcess(18);
    measuring = owner;
    start_x = -1;
    OutputDebugStringA("LOCK original\n");
    for (int i = 0; i < 80 && moved != owner; ++i) pump(100);
    if (moved != owner) ExitProcess(19);
    ShowCursor(1);
    say("OK");
    ExitProcess(0);
#else
    int far = 2 * GetSystemMetrics(0);
    for (int i = 0; i < 40 && (raw < far || legacy < far); ++i) {
        pump(500);
        say("moving");
    }
    int done = raw >= far && legacy >= far;
    // The position inside the clip is the one that the program has set.
    int p[2];
    if (!SetCursorPos(area[0] + 5, area[1] + 7) || !GetCursorPos(p) || p[0] != area[0] + 5 || p[1] != area[1] + 7)
        ExitProcess(6);
    ClipCursor(0);
    ShowCursor(1);
    center[0] = 0;
    say(done ? "OK" : "FAILED");
    ExitProcess(done ? 0 : 7);
#endif
}
#endif
