// SPDX-License-Identifier: MIT
// #3114. Enter activates OK when the list is closed. In a separate run,
// press F4, then Enter. Only the list should close. Enter again presses OK.
// F4, Down, F4, Enter should confirm the second item (43).
// OK on the first item exits 42, Escape exits 2 and a missing command times out with 90.
#include <stdint.h>
typedef uint16_t W;
typedef intptr_t (__stdcall *DialogProc)(void *, uint32_t, uintptr_t, intptr_t);
#define API __declspec(dllimport) __stdcall
API void *GetModuleHandleW(const W *);
API intptr_t DialogBoxIndirectParamW(void *, const void *, void *, DialogProc, intptr_t);
API int EndDialog(void *, intptr_t);
API void *GetDlgItem(void *, int);
API void *SetFocus(void *);
API void *GetFocus(void);
API intptr_t SendMessageW(void *, uint32_t, uintptr_t, intptr_t);
API uintptr_t SetTimer(void *, uintptr_t, uint32_t, void *);
API void OutputDebugStringA(const char *);
API void ExitProcess(uint32_t);
enum { OK = 1, CANCEL = 2, LIST = 7, CB_ADDSTRING = 0x143, CB_GETCURSEL = 0x147, CB_SETCURSEL = 0x14e };

static intptr_t __stdcall proc(void *h, uint32_t msg, uintptr_t w, intptr_t l) {
    (void)l;
    if (msg == 0x110) { // WM_INITDIALOG
        void *box = GetDlgItem(h, LIST);
        if (!box || SendMessageW(box, CB_ADDSTRING, 0, (intptr_t)L"First") != 0 ||
            SendMessageW(box, CB_ADDSTRING, 0, (intptr_t)L"Second") != 1 ||
            SendMessageW(box, CB_SETCURSEL, 0, 0) != 0) ExitProcess(91);
        SetFocus(box);
        if (GetFocus() != box || !SetTimer(h, 1, 15000, 0)) ExitProcess(92);
        OutputDebugStringA("COMBO_READY\n");
        return 0;
    }
    if (msg == 0x113) return EndDialog(h, 90); // WM_TIMER
    if (msg == 0x111 && w == OK) { // WM_COMMAND, BN_CLICKED
        intptr_t item = SendMessageW(GetDlgItem(h, LIST), CB_GETCURSEL, 0, 0);
        return EndDialog(h, item == 0 ? 42 : item == 1 ? 43 : 93);
    }
    if (msg == 0x111 && w == CANCEL) return EndDialog(h, 2);
    return 0;
}

// DLGTEMPLATE with a CBS_DROPDOWNLIST and BS_DEFPUSHBUTTON, DWORD aligned.
#define PAIR(v) (W)(v), (W)((uint32_t)(v) >> 16)
static const _Alignas(4) W dialog[] = {
    PAIR(0x90c80880), 0, 0, 2, 40, 40, 160, 70, 0, 0, 'C', 'o', 'm', 'b', 'o', 0, 0,
    PAIR(0x50210203), 0, 0, 10, 10, 140, 90, LIST, 0xffff, 0x85, 0, 0, 0,
    PAIR(0x50010001), 0, 0, 100, 45, 50, 16, OK, 0xffff, 0x80, 'O', 'K', 0, 0};

void mainCRTStartup(void) {
    ExitProcess((uint32_t)DialogBoxIndirectParamW(GetModuleHandleW(0), dialog, 0, proc, 0));
}
