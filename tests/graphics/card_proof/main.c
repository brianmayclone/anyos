// SPDX-License-Identifier: MIT
// Which card draws for a Windows program, does it draw right, and how fast?
//   proof-d3d11.exe [seconds] [hold] [show]   also -d3d12, -vulkan and -opengl, built by build.sh
//
// 1. One picture of a 3D scene is read back and compared with rays calculated here.
// 2. The same picture is read from the window, so it also got there.
// 3. The card works off a long chain of numbers for each pixel, compared as well.
// 4. Both are repeated for so many seconds each, which gives the two speeds.
// The last picture stays for "hold" seconds, for a picture of the screen. After that the
// scene turns for "show" seconds, for people who watch, or until the window is closed.
//
// "PROOF name PASS" is the last line of a good run. It does not say that a real card
// has drawn: that is in the line "card", which must name it.
#include <stdarg.h>
#include "proof.h"

static char card_name[160] = "nothing", card_line[420];
static uint32_t seen[WORK_SIDE * WORK_SIDE];

void say(const char *format, ...) {
    va_list list;
    va_start(list, format);
    printf("PROOF %s ", API), vprintf(format, list), putchar('\n');
    va_end(list);
    fflush(stdout);
}
void use_card(const char *name, unsigned vendor, unsigned device, const char *more) {
    snprintf(card_name, sizeof card_name, "%s", name);
    char numbers[16] = ""; // OpenGL does not know them
    if (vendor) snprintf(numbers, sizeof numbers, "%04x:%04x ", vendor, device);
    snprintf(card_line, sizeof card_line, "card \"%s\" %s%s", name, numbers, more);
    say("%s", card_line);
}
double now(void) {
    LARGE_INTEGER t, hz;
    QueryPerformanceCounter(&t), QueryPerformanceFrequency(&hz);
    return (double)t.QuadPart / hz.QuadPart;
}
static void messages(void) {
    MSG m;
    while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m);
}
static LRESULT CALLBACK handle(HWND window, UINT what, WPARAM w, LPARAM l) {
    if (what == WM_ERASEBKGND) return 1;
    return DefWindowProcA(window, what, w, l);
}
// The client area of the window as the scene has it, red in the lowest byte.
static int read_window(HWND window) {
    BITMAPINFO info = {.bmiHeader = {sizeof info.bmiHeader, WIDTH, -HEIGHT, 1, 32, BI_RGB, 0, 0, 0, 0, 0}};
    void *bits;
    HDC from = GetDC(window), to = CreateCompatibleDC(from);
    HBITMAP picture = CreateDIBSection(from, &info, DIB_RGB_COLORS, &bits, NULL, 0);
    HGDIOBJ before = picture ? SelectObject(to, picture) : NULL;
    int done = before && BitBlt(to, 0, 0, WIDTH, HEIGHT, from, 0, 0, SRCCOPY);
    GdiFlush();
    for (int i = 0; done && i < WIDTH * HEIGHT; i++) {
        uint32_t p = ((uint32_t *)bits)[i];
        seen[i] = 0xff000000 | (p & 0xff00) | (p >> 16 & 255) | (p & 255) << 16;
    }
    if (before) SelectObject(to, before);
    if (picture) DeleteObject(picture);
    DeleteDC(to), ReleaseDC(window, from);
    return done;
}
static int right(const char *what, Result r, unsigned least) {
    say("%s: %u of %u points wrong, %u on cubes", what, r.wrong, r.checked, r.cubes);
    return !r.wrong && r.checked >= least;
}

static int prove(HWND window, double seconds) {
    const float angle = 0.7f;
    enum { ENOUGH = WIDTH * HEIGHT / 2, FIRST_ROUNDS = 256 };
    double start = now();
    NEED(api_start(window));
    say("ready after %.0f ms", (now() - start) * 1e3);
    char title[240];
    snprintf(title, sizeof title, "%s on %s", API, card_name);
    SetWindowTextA(window, title);

    NEED(api_scene(angle, seen, 1));
    Result r = compare(seen, angle);
    NEED(right("scene", r, ENOUGH) && r.cubes > WIDTH * HEIGHT / 10);
    // A window may take a moment to show what it got.
    for (double until = now() + 3;;) {
        messages();
        NEED(read_window(window));
        r = compare(seen, angle);
        if (!r.wrong || now() > until) break;
        Sleep(50);
    }
#ifndef _WIN64
    // In WXE a thread of a 32-bit program reads from a window only what it has drawn itself,
    // and DXVK draws with a thread of its own. The picture of the screen shows the window.
    if (r.wrong) right("window, as this thread sees it", r, ENOUGH);
    else
#endif
    NEED(right("window", r, ENOUGH));

    NEED(api_work(FIRST_ROUNDS, 1, seen));
    NEED(right("work", compare_work(seen, FIRST_ROUNDS, 1), 1));

    unsigned frames = 0;
    double from = now(), took = 0;
    while (took < seconds) {
        NEED(api_scene(angle + (float)took, NULL, 1));
        messages(), frames++, took = now() - from;
    }
    say("speed: %.1f pictures per second in the window, %u in %.1f s", frames / took, frames, took);

    // Almost nothing to compute, so this is the way to the card and back.
    enum { TURNS = 20 };
    from = now();
    for (int i = 0; i < TURNS; i++) NEED(api_work(1, i, NULL));
    say("empty work and back: %.2f ms", (now() - from) * 1e3 / TURNS);

    // As many rounds as fit into about a twentieth of a second, so the card never seems to hang.
    uint32_t rounds = FIRST_ROUNDS;
    double each = 0;
    for (;;) {
        from = now();
        NEED(api_work(rounds, rounds, NULL));
        each = now() - from;
        if (each > 0.03 || rounds >= 1u << 20) break;
        rounds *= 2;
    }
    unsigned passes = 0;
    for (from = now(), took = 0; took < seconds; passes++, took = now() - from) {
        NEED(api_work(rounds, passes, NULL));
        messages();
    }
    say("speed: %.1f billion rounds per second, %u passes of %u rounds in %.1f s",
        (double)passes * rounds * WORK_SIDE * WORK_SIDE / took / 1e9, passes, rounds, took);
    // After all that the card must still be right.
    if (rounds > 4096) rounds = 4096;
    NEED(api_work(rounds, 77, seen));
    NEED(right("work at the end", compare_work(seen, rounds, 77), 1));
    NEED(api_scene(angle, seen, 1));
    NEED(right("scene at the end", compare(seen, angle), ENOUGH));
    return 1;
}

// At most about 60 pictures per second: this is to be looked at, not measured.
static int turn(HWND window, double seconds) {
    const double from = now();
    double before = from, longest = 0;
    unsigned frames = 0;
    for (double t = 0; t < seconds; t = now() - from) {
        messages();
        if (!IsWindow(window)) break;
        NEED(api_scene(0.7f + (float)t, NULL, 1));
        frames++;
        const double left = from + t + 1.0 / 60 - now();
        if (left > 0) Sleep((DWORD)(left * 1e3));
        const double end = now();
        if (end - before > longest) longest = end - before;
        before = end;
    }
    say("shown: %.1f pictures per second, longest picture %.0f ms, %u in %.1f s", frames / (now() - from), longest * 1e3,
        frames, now() - from);
    return 1;
}

int main(int count, char **words) {
    const double seconds = count > 1 ? atof(words[1]) : 5, hold = count > 2 ? atof(words[2]) : 0,
                 show = count > 3 ? atof(words[3]) : 0;
    WNDCLASSA class = {.lpfnWndProc = handle, .hInstance = GetModuleHandleA(NULL), .lpszClassName = "Proof",
                       .hCursor = LoadCursorA(NULL, (LPCSTR)IDC_ARROW)};
    RegisterClassA(&class);
    RECT area = {0, 0, WIDTH, HEIGHT};
    const DWORD style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
    AdjustWindowRect(&area, style, FALSE);
    HWND window = CreateWindowA("Proof", API, style | WS_VISIBLE, 40, 60, area.right - area.left, area.bottom - area.top,
                                NULL, NULL, class.hInstance, NULL);
    messages();
    int good = window && prove(window, seconds);
    if (good) say("%s", card_line); // once more, as other lines of the log can cut through the first
    say("%s", good ? "PASS" : "FAIL"); // before the wait, which the test uses for its picture
    for (double until = now() + hold; now() < until; Sleep(20)) messages();
    if (good && show > 0) good = turn(window, show);
    api_end();
    return !good;
}
