// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef struct { U length, flags, show; int min[2], max[2], x0, y0, x1, y1; } Placement;
#define API __declspec(dllimport)
API H GetModuleHandleA(const char *);
API __declspec(noreturn) void ExitProcess(U);
API H CreateDialogIndirectParamW(H, const void *, H, H (*)(H,U,H,H), H);
API int DestroyWindow(H);
API int SetWindowPlacement(H, const Placement *);
API int GetWindowPlacement(H, Placement *);
#ifdef TEST_OPEN
#include "windows_open_dialog.h"
#elif defined(TEST_SAVE)
#include "windows_save_dialog.h"
#endif
static int destroyed;
static H proc(H h, U msg, H w, H l) {
    (void)w; (void)l;
    if (msg == 2) {
        Placement p = {.length=sizeof p};
        destroyed = GetWindowPlacement(h,&p) && p.x0 == 38 && p.y0 == 60 &&
                    p.x1 == 238 && p.y1 == 170 && !p.show;
    }
    return 0;
}
void mainCRTStartup(void) {
    static const uint16_t classic[] = {0, 0x8000, 0, 0, 0, 0, 0, 240, 160, 0, 0, 0};
    H h = CreateDialogIndirectParamW(GetModuleHandleA(0),classic,0,proc,0);
    if (!h) ExitProcess(1);
    Placement p = {0};
    if (GetWindowPlacement(h,&p) || SetWindowPlacement(h,&p)) ExitProcess(2);
    p.length = sizeof p;
    if (!GetWindowPlacement(h,&p) || p.show || p.x1 <= p.x0 || p.y1 <= p.y0) ExitProcess(3);
    p.x0 = 38; p.y0 = 60; p.x1 = 238; p.y1 = 170; p.show = 4;
    if (!SetWindowPlacement(h,&p)) ExitProcess(4);
    Placement actual = {.length=sizeof p};
    if (!GetWindowPlacement(h,&actual) || actual.x0 != 38 || actual.y0 != 60 ||
        actual.x1 != 238 || actual.y1 != 170 || actual.show != 1) ExitProcess(5);
#if defined(TEST_OPEN) || defined(TEST_SAVE)
    // The owner is the visible dialog, not the most recently created helper.
    H helper = CreateDialogIndirectParamW(GetModuleHandleA(0),classic,0,proc,0);
    if (!helper || helper == h) ExitProcess(90);
#ifdef TEST_OPEN
    check_open(h);
#elif defined(TEST_SAVE)
    check_save(h);
#endif
    if (!DestroyWindow(helper)) ExitProcess(91);
#endif
    p.x1 = p.x0;
    if (SetWindowPlacement(h,&p)) ExitProcess(6);
    actual.show = 0;
    if (!SetWindowPlacement(h,&actual) || !GetWindowPlacement(h,&p) || p.show) ExitProcess(7);
    if (!DestroyWindow(h)) ExitProcess(8);
    if (!destroyed) ExitProcess(9);
    if (GetWindowPlacement(h,&p)) ExitProcess(10);
    ExitProcess(0);
}
