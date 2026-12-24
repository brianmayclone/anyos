// SPDX-License-Identifier: MIT
// Copy the class of a control, register it under another name and create
// controls from it, as setup programs do for links that look like buttons.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetLastError(void);
API int GetClassInfoW(U, const W *, U *);
API int GetClassInfoA(U, const char *, U *);
API int GetClassInfoExW(U, const W *, U *);
API W RegisterClassW(const U *);
API W RegisterClassA(const U *);
API int GetClassNameW(U, W *, int);
API U CreateWindowExW(U, const W *, const W *, U, int, int, int, int, U, U, U, U);
API U CreateWindowExA(U, const char *, const char *, U, int, int, int, int, U, U, U, U);
API int DestroyWindow(U);
API U DefWindowProcW(U, U, U, U);
API U SendMessageW(U, U, U, U);
API U CallWindowProcW(U, U, U, U, U);
API U SetWindowLongW(U, int, U);
API int GetWindowTextW(U, W *, int);

API U GetParent(U);
API int PeekMessageW(U *, U, U, U, U);
API int DispatchMessageW(const U *);
API void Sleep(U);

static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static U base, seen;
static U __stdcall hook(U h, U msg, U w, U l) {
    ++seen;
    return CallWindowProcW(base, h, msg, w, l);
}

// A class with a procedure of its own in front of the control's.
static U created, drawn, chained;
static U __stdcall picture(U h, U msg, U w, U l) {
    if (msg == 1) ++created;
    if (msg == 0x111f) return 77;
    return CallWindowProcW(chained, h, msg, w, l);
}
// A framework's procedure: it serves one message per window and installs the
// procedure of the object, which gets everything from then on.
static U first, later;
static U __stdcall object_proc(U h, U msg, U w, U l) {
    if (msg == 1) ++later;
    return CallWindowProcW(chained, h, msg, w, l);
}
static U __stdcall first_proc(U h, U msg, U w, U l) {
    if (++first > 1) ExitProcess(21);
    SetWindowLongW(h, -4, (U)object_proc);
    return object_proc(h, msg, w, l);
}
static U __stdcall frame_proc(U h, U msg, U w, U l) {
    if (msg == 0x2b && w == 9) drawn = *(U *)l; // WM_DRAWITEM
    return DefWindowProcW(h, msg, w, l);
}

void mainCRTStartup(void) {
    U wc[10], ex[12] = {48}, other[10];
    W name[32];
    if (!GetClassInfoW(0, L"BUTTON", wc) || !wc[1] || !same((const W *)wc[9], L"Button")) ExitProcess(1);
    if (!GetClassInfoExW(0, (const W *)0x80, ex) || ex[2] != wc[1] || ex[1] != wc[0]) ExitProcess(2);
    if (!GetClassInfoW(0, L"Static", other) || other[1] == wc[1]) ExitProcess(3);
    if (GetClassInfoW(0, L"NoSuchClass", other) || GetLastError() != 1411) ExitProcess(4);
    wc[9] = (U)L"ProbeLink";
    if (!RegisterClassW(wc)) ExitProcess(5);
    if (!GetClassInfoA(0, "Static", other)) ExitProcess(6);
    other[9] = (U)"ProbeLabel";
    if (!RegisterClassA(other)) ExitProcess(7);
    U frame[10] = {[1] = (U)frame_proc, [9] = (U)L"ProbeFrame"};
    if (!RegisterClassW(frame)) ExitProcess(8);
    U top = CreateWindowExW(0, L"ProbeFrame", L"Derived classes", 0x10000000, 30, 30, 320, 180, 0, 0, 0, 0);
    if (!top) ExitProcess(9);
    // A check box keeps its state, which proves the native control behind it.
    U box = CreateWindowExW(0, L"ProbeLink", L"Derived", 0x50000003, 20, 20, 160, 30, top, 7, 0, 0);
    if (!box || GetClassNameW(box, name, 32) != 9 || !same(name, L"ProbeLink")) ExitProcess(10);
    SendMessageW(box, 0xf1, 1, 0);
    if (SendMessageW(box, 0xf0, 0, 0) != 1 || GetWindowTextW(box, name, 32) != 7 || !same(name, L"Derived"))
        ExitProcess(11);
    U label = CreateWindowExA(0, "probelabel", "Text", 0x50000000, 20, 70, 160, 30, top, 8, 0, 0);
    if (!label || GetClassNameW(label, name, 32) != 10 || GetWindowTextW(label, name, 32) != 4) ExitProcess(12);
    // The class procedure also restores a subclassed control.
    base = SetWindowLongW(box, -4, (U)hook);
    if (!base || SendMessageW(box, 0xf0, 0, 0) != 1 || !seen) ExitProcess(13);
    SetWindowLongW(box, -4, wc[1]);
    seen = 0;
    if (SendMessageW(box, 0xf0, 0, 0) != 1 || seen || !DestroyWindow(top)) ExitProcess(14);
    top = CreateWindowExW(0, L"ProbeFrame", L"Pictures", 0x10000000, 30, 30, 320, 180, 0, 0, 0, 0);
    if (!top || !GetClassInfoW(0, L"Static", other)) ExitProcess(15);
    chained = other[1];
    other[1] = (U)picture;
    other[9] = (U)L"ProbePicture";
    if (!RegisterClassW(other)) ExitProcess(16);
    for (U i = 1; i < 3; ++i) { // SS_OWNERDRAW
        U child = CreateWindowExW(0, L"ProbePicture", 0, 0x5000000d, 20, 20, 90, 60, top, 9, 0, 0);
        if (!child || created != i || GetParent(child) != top) ExitProcess(17);
        if (GetClassNameW(child, name, 32) != 12 || SendMessageW(child, 0x111f, 0, 0) != 77) ExitProcess(18);
        drawn = 0;
        U msg[7];
        for (U k = 0; k < 200 && !drawn; ++k) {
            if (PeekMessageW(msg, 0, 0, 0, 1)) DispatchMessageW(msg);
            else Sleep(5);
        }
        if (drawn != 5 || !DestroyWindow(child)) ExitProcess(19); // ODT_STATIC
    }
    if (!GetClassInfoW(0, L"Edit", other)) ExitProcess(22);
    chained = other[1];
    other[1] = (U)first_proc;
    other[9] = (U)L"ProbeObject";
    if (!RegisterClassW(other)) ExitProcess(23);
    U field = CreateWindowExW(0, L"ProbeObject", L"Field", 0x50000000, 20, 20, 90, 24, top, 9, 0, 0);
    if (!field || first != 1 || later != 1 || GetWindowTextW(field, name, 32) != 5) ExitProcess(24);
    ExitProcess(DestroyWindow(top) ? 0 : 20);
}
