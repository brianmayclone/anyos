// SPDX-License-Identifier: MIT
// A dialog with a focused check box and a default button. Press Space, then
// Enter: Space changes the mark, Enter presses the default button. Exit 0 on
// success, 1 if Enter changed the mark, 2 without Space, 3 after 60 seconds.
#include <stdint.h>
typedef uint16_t W;
typedef intptr_t (__stdcall *DialogProc)(void *, uint32_t, uintptr_t, intptr_t);
#define API __declspec(dllimport)
API void *__stdcall GetModuleHandleW(const W *);
API intptr_t __stdcall DialogBoxIndirectParamW(void *, const void *, void *, DialogProc, intptr_t);
API int __stdcall EndDialog(void *, intptr_t);
API void *__stdcall GetDlgItem(void *, int);
API void *__stdcall SetFocus(void *);
API uint32_t __stdcall IsDlgButtonChecked(void *, int);
API uintptr_t __stdcall SetTimer(void *, uintptr_t, uint32_t, void *);
API void __stdcall ExitProcess(uint32_t);
enum { OK = 1, MARK = 7 };
static int clicks;

static intptr_t __stdcall proc(void *h, uint32_t msg, uintptr_t w, intptr_t l) {
    (void)l;
    if (msg == 0x110) { // WM_INITDIALOG
        SetFocus(GetDlgItem(h, MARK));
        SetTimer(h, 1, 60000, 0);
        return 0; // the focus is set
    }
    if (msg == 0x113) EndDialog(h, 3);
    if (msg != 0x111) return 0;
    if ((w & 0xffff) == MARK && ++clicks > 1) EndDialog(h, 1);
    if ((w & 0xffff) == OK) EndDialog(h, clicks == 1 && IsDlgButtonChecked(h, MARK) ? 0 : 2);
    return 1;
}

// DLGTEMPLATE and two DLGITEMTEMPLATE, each item on a DWORD boundary.
#define PAIR(v) (W)(v), (W)((uint32_t)(v) >> 16)
static const _Alignas(4) W dialog[] = {
    PAIR(0x90c80880), 0, 0, 2, 40, 40, 160, 60, 0, 0, 'E', 'n', 't', 'e', 'r', 0, 0,
    PAIR(0x50010003), 0, 0, 10, 10, 100, 12, MARK, 0xffff, 0x80, 'M', 'a', 'r', 'k', 0, 0, 0,
    PAIR(0x50010001), 0, 0, 100, 40, 50, 14, OK, 0xffff, 0x80, 'O', 'K', 0, 0};

void mainCRTStartup(void) {
    ExitProcess((uint32_t)DialogBoxIndirectParamW(GetModuleHandleW(0), dialog, 0, proc, 0));
}
