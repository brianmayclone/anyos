// SPDX-License-Identifier: MIT
// Built-in Win64 buttons. A nonzero exit identifies the failed line.
#include <windows.h>
#include <commctrl.h>

#ifndef BCM_GETIDEALSIZE
#define BCM_GETIDEALSIZE 0x1601
#endif

_Static_assert(sizeof(LPARAM) == 8 && sizeof(SIZE) == 8, "expected Win64 SIZE");
#define CHECK(expr) do { if (!(expr)) ExitProcess(__LINE__); } while (0)

static void check_size(HWND button) {
    SIZE short_size = {0, 0}, long_size = {0, 0}, restored = {0, 0};
    CHECK(button);
    CHECK(!SendMessageW(button, BCM_GETIDEALSIZE, 0, 0));
    CHECK(SendMessageW(button, BCM_GETIDEALSIZE, 0, (LPARAM)&short_size));
    CHECK(short_size.cx > 0 && short_size.cy > 0);

    CHECK(SetWindowTextW(button, L"&OK"));
    CHECK(SendMessageW(button, BCM_GETIDEALSIZE, 0, (LPARAM)&restored));
    CHECK(restored.cx == short_size.cx && restored.cy == short_size.cy);
    CHECK(SetWindowTextW(button, L"&&OK"));
    CHECK(SendMessageW(button, BCM_GETIDEALSIZE, 0, (LPARAM)&restored));
    CHECK(restored.cx > short_size.cx);

    // The control rectangle stays fixed. Only the single-line caption changes.
    CHECK(SetWindowTextW(button, L"Install all selected components"));
    CHECK(SendMessageW(button, BCM_GETIDEALSIZE, 0, (LPARAM)&long_size));
    CHECK(long_size.cx > short_size.cx && long_size.cy == short_size.cy);

    CHECK(SetWindowTextW(button, L"OK"));
    CHECK(SendMessageW(button, BCM_GETIDEALSIZE, 0, (LPARAM)&restored));
    CHECK(restored.cx == short_size.cx && restored.cy == short_size.cy);
}

void mainCRTStartup(void) {
    HINSTANCE self = GetModuleHandleW(NULL);
    HWND top = CreateWindowExW(0, L"STATIC", L"Button sizing", WS_POPUP,
                               0, 0, 320, 100, NULL, NULL, self, NULL);
    CHECK(top);
    check_size(CreateWindowExW(0, L"BUTTON", L"OK", WS_CHILD | BS_PUSHBUTTON,
                               0, 0, 80, 24, top, (HMENU)1, self, NULL));
    check_size(CreateWindowExW(0, L"BUTTON", L"OK", WS_CHILD | BS_CHECKBOX,
                               0, 30, 80, 24, top, (HMENU)2, self, NULL));

    HWND label = CreateWindowExW(0, L"STATIC", L"OK", WS_CHILD,
                                 0, 60, 80, 24, top, (HMENU)3, self, NULL);
    SIZE untouched = {123, 456};
    CHECK(label);
    CHECK(!SendMessageW(label, BCM_GETIDEALSIZE, 0, (LPARAM)&untouched));
    CHECK(untouched.cx == 123 && untouched.cy == 456);
    CHECK(DestroyWindow(top));
    ExitProcess(0);
}
