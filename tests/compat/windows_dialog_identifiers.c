// SPDX-License-Identifier: MIT
// Controls of a dialog whose title is a number instead of a text. Only the
// image of a static control uses it. The others start without text, and the
// dialog opens.
#include <stdint.h>
typedef intptr_t I;
typedef uintptr_t H;
#define API __declspec(dllimport)
API H __stdcall CreateDialogIndirectParamW(H, const void *, H, I(__stdcall *)(H, unsigned, H, I), I);
API unsigned __stdcall GetDlgItemTextW(H, int, uint16_t *, int);
API H __stdcall GetDlgItem(H, int);
API int __stdcall SetDlgItemTextW(H, int, const uint16_t *);
API int __stdcall DestroyWindow(H);
API __declspec(noreturn) void __stdcall ExitProcess(unsigned);

static I __stdcall answer(H window, unsigned message, H w, I l) {
    (void)window, (void)w, (void)l;
    return message == 0x110;
}

// WS_CHILD of a class with this atom, its number and its title
#define CONTROL(atom, id, ...) 0, 0x4000, 0, 0, 10, 10, 80, 12, id, 0xffff, atom, __VA_ARGS__, 0
static const _Alignas(4) uint16_t template[] = {
    0, 0x8008, 0, 0, 4, 0, 0, 140, 80, 0, 0, 0, // WS_POPUP, four controls
    CONTROL(0x82, 10, 0xffff, 0xbfc),
    CONTROL(0x80, 11, 0xffff, 7),
    CONTROL(0x82, 12, 0xffff, 0),
    CONTROL(0x82, 13, 'T', 0),
};

void start(void) {
    H dialog = CreateDialogIndirectParamW(0, template, 0, answer, 0);
    if (!dialog) ExitProcess(1);
    uint16_t text[8];
    for (int id = 10; id < 13; ++id)
        if (!GetDlgItem(dialog, id) || GetDlgItemTextW(dialog, id, text, 8)) ExitProcess(id);
    if (GetDlgItemTextW(dialog, 13, text, 8) != 1 || text[0] != 'T') ExitProcess(13);
    if (!SetDlgItemTextW(dialog, 10, L"ab") || GetDlgItemTextW(dialog, 10, text, 8) != 2) ExitProcess(2);
    ExitProcess(DestroyWindow(dialog) ? 0 : 3);
}
