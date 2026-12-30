// SPDX-License-Identifier: MIT
// Both ANSI and wide indirect dialog APIs take a UTF-16 template in memory.
#include <stdint.h>
typedef uint32_t U;
typedef int (__stdcall *Proc)(U, U, U, U);
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetModuleHandleW(const uint16_t *);
API U GetProcessHeap(void);
API void *HeapAlloc(U, U, U);
API int HeapFree(U, U, void *);
API U CreateDialogIndirectParamA(U, const uint16_t *, U, Proc, U);
API U CreateDialogIndirectParamW(U, const uint16_t *, U, Proc, U);
API int DialogBoxIndirectParamA(U, const uint16_t *, U, Proc, U);
API int DialogBoxIndirectParamW(U, const uint16_t *, U, Proc, U);
API U GetDlgItem(U, int);
API int GetWindowTextW(U, uint16_t *, int);
API int MapDialogRect(U, int *);
API int GetClientRect(U, int *);
API int EndDialog(U, int);
API int DestroyWindow(U);
API int IsWindow(U);
API int IsIconic(U);
API int IsZoomed(U);
API uint16_t RegisterClassExW(const U *);
API U DefWindowProcW(U, U, U, U);
API U CreateWindowExW(U, const uint16_t *, const uint16_t *, U, int, int, int, int, U, U, U, U);
API U GetParent(U);
API U GetFocus(void);
API U SetFocus(U);
API int GetClassNameA(U, char *, int);
API int GetClassNameW(U, uint16_t *, int);

static _Alignas(4) uint16_t dialog[] = {
    0, 0x80c8, 0, 0, 1, 0, 0, 160, 80, // WS_POPUP | WS_CAPTION | WS_SYSMENU
    0, 0, 'D', 'l', 'g', 0, 0,         // default class, title, DWORD padding
    0, 0x5001, 0, 0, 8, 8, 64, 18, 42, // visible tab-stop button
    0xffff, 0x80, 'O', 'K', 0, 0,
};

static U base, state, window, child;
static int __stdcall callback(U h, U msg, U w, U l) {
    if (msg == 0x110) { // WM_INITDIALOG
        if (!h || state || l != 0xabc00000u + base) ExitProcess(base + 1);
        if (!!IsIconic(h) != (base == 10) || !!IsZoomed(h) != (base == 20))
            ExitProcess(base + 9);
        window = h;
        child = GetDlgItem(h, 42);
        if (!child || child != w) ExitProcess(base + 2);
        uint16_t text[8];
        char cls[8];
        if (GetClassNameA(child, cls, 8) != 6 || cls[0] != 'B' || cls[5] != 'n' || cls[6]) ExitProcess(71);
        if (GetClassNameW(child, text, 4) != 3 || text[2] != 't' || text[3]) ExitProcess(72);
        if (GetClassNameW(h, text, 8) != 6 || text[0] != '#' || text[5] != '0') ExitProcess(73);
        if (GetWindowTextW(child, text, 8) != 2 || text[0] != 'O' || text[1] != 'K' || text[2])
            ExitProcess(base + 3);
        state = 1;
        if ((base == 30 || base == 40) && !EndDialog(h, 0x12340000 + base)) ExitProcess(base + 4);
        return 1;
    }
    if (msg == 2 || msg == 0x82) { // WM_DESTROY, then WM_NCDESTROY
        if (window != h || state != (msg == 2 ? 1u : 2u)) ExitProcess(base + 5);
        ++state;
    }
    return 0;
}

static int __stdcall empty_proc(U h, U msg, U w, U l) {
    (void)h; (void)msg; (void)w; (void)l;
    return 0;
}

void mainCRTStartup(void) {
    U instance = GetModuleHandleW(0);
    if (!instance) ExitProcess(1);
    U heap = GetProcessHeap();
    uint16_t *short_data = HeapAlloc(heap, 0, 16);
    if (!short_data) ExitProcess(2);
    for (U i = 0; i < 8; ++i) short_data[i] = dialog[i];
    if (CreateDialogIndirectParamA(instance, short_data, 0, callback, 0)) ExitProcess(3);
    HeapFree(heap, 0, short_data);
    if (DialogBoxIndirectParamW(instance, 0, 0, callback, 0) != -1) ExitProcess(4);
    for (base = 10; base <= 40; base += 10) {
        state = window = child = 0;
        U param = 0xabc00000u + base;
        // The same hidden dialog can have normal, minimized or maximized style.
        dialog[1] = 0x80c8 | (base == 10 ? 0x2000 : base == 20 ? 0x0100 : 0);
        if (base < 30) {
            U h = base == 10 ? CreateDialogIndirectParamA(instance, dialog, 0, callback, param)
                             : CreateDialogIndirectParamW(instance, dialog, 0, callback, param);
            if (!h || window != h || state != 1 || !IsWindow(h) || !IsWindow(child))
                ExitProcess(base + 6);
            if (DestroyWindow(0) || !IsWindow(h) || state != 1) ExitProcess(74);
            if (!DestroyWindow(h)) ExitProcess(base + 7);
        } else {
            int result = base == 30 ? DialogBoxIndirectParamA(instance, dialog, 0, callback, param)
                                    : DialogBoxIndirectParamW(instance, dialog, 0, callback, param);
            if ((U)result != 0x12340000 + base) ExitProcess(base + 6);
        }
        if (state != 3 || IsWindow(window) || IsWindow(child)) ExitProcess(base + 8);
    }
    // A non-child popup has a real owner, independent of the dialog sessions.
    static const uint16_t name[] = L"IndirectOwner32";
    U wc[12] = {sizeof wc, 0, (U)DefWindowProcW, [5] = instance, [10] = (U)name};
    if (!RegisterClassExW(wc)) ExitProcess(5);
    U owner = CreateWindowExW(0, name, L"Owner", 0x00cf0000, 20, 20, 320, 200,
                              0, 0, instance, 0);
    if (!owner || !IsWindow(owner)) ExitProcess(6);
    for (base = 50; base <= 60; base += 10) {
        state = window = child = 0;
        U param = 0xabc00000u + base;
        U h = base == 50 ? CreateDialogIndirectParamA(instance, dialog, owner, callback, param)
                         : CreateDialogIndirectParamW(instance, dialog, owner, callback, param);
        if (!h || window != h || state != 1 || !IsWindow(h) || !IsWindow(child))
            ExitProcess(base + 6);
        SetFocus(child);
        if (GetFocus() != child) ExitProcess(base + 3);
        if (GetParent(h) != owner || GetParent(child) != h) ExitProcess(base + 4);
        // First close the popup and reuse its owner. Then close the owner first.
        if (!DestroyWindow(base == 50 ? h : owner)) ExitProcess(base + 7);
        if (state != 3 || IsWindow(h) || IsWindow(child)) ExitProcess(base + 8);
        if (!!IsWindow(owner) != (base == 50)) ExitProcess(base + 9);
    }
    static _Alignas(4) uint16_t legacy[] = {
        0x40, 0x80c8, 0, 0, 1, 0, 0, 120, 80, 0, 0, 0, 8,
        'M','S',' ','S','a','n','s',' ','S','e','r','i','f',0, 0, // DWORD padding
        0, 0x5001, 0, 0, 8, 8, 40, 16, 42,
        0xffff, 0x80, 'O', 'K', 0, 0,
    };
    U h = CreateDialogIndirectParamW(instance, legacy, 0, empty_proc, 0);
    // Keep both dialogs alive. Changing the template for the second must
    // leave the first dialog's base units and button dimensions intact.
    legacy[12] = 12;
    U large = CreateDialogIndirectParamW(instance, legacy, 0, empty_proc, 0);
    int rect[4] = {-4, -8, 40, 80};
    if (!h || !MapDialogRect(h, rect) || rect[0] != -6 || rect[1] != -13 ||
        rect[2] != 60 || rect[3] != 130) ExitProcess(76);
    int small[4], big[4], units[4] = {0, 0, 40, 16};
    if (!large || large == h || !MapDialogRect(large, units)) ExitProcess(77);
    if (!GetClientRect(GetDlgItem(h, 42), small) || small[2] != 60 || small[3] != 26)
        ExitProcess(78);
    if (!GetClientRect(GetDlgItem(large, 42), big) || big[2] != units[2] || big[3] != units[3] ||
        big[2] <= small[2] || big[3] <= small[3]) ExitProcess(79);
    if (!DestroyWindow(large) || !DestroyWindow(h)) ExitProcess(80);
    ExitProcess(0);
}
