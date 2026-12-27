// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef H (*Proc)(H, U, H, H);
#define API __declspec(dllimport)
API H GetProcessHeap(void);
API uint16_t RegisterClassExW(const void *);
API uint16_t RegisterClassExA(const void *);
API int SetWindowTextA(H, const char *);
API int GetWindowTextA(H, char *, int);
API int GetWindowTextW(H, uint16_t *, int);
API H DefDlgProcA(H, U, H, H);
static int custom_seen;
static H custom_frame(H h, U msg, H w, H l) {
    if (msg == 0x110) custom_seen = 1;
    return DefDlgProcA(h, msg, w, l);
}
static H custom_dialog(H h, U msg, H w, H l) {
    (void)h;
    (void)w;
    if (msg == 0x110 && custom_seen == 1 && l == 42) custom_seen = 2;
    return 0;
}
API void *HeapAlloc(H, U, H);
API int HeapFree(H, U, void *);
API H GetModuleHandleA(const char *);
API H LoadLibraryA(const char *);
API H GetProcAddress(H, const char *);
API __declspec(noreturn) void ExitProcess(U);
API H CreateDialogIndirectParamW(H, const void *, H, Proc, H);
API H CreateDialogParamW(H, H, H, Proc, H);
API H CreateDialogParamA(H, H, H, Proc, H);
API H DialogBoxParamA(H, H, H, Proc, H);
API U GetDlgItemTextA(H, int, char *, int);
API int SetDlgItemTextA(H, int, const char *);
API H SendDlgItemMessageA(H, int, U, H, H);
API int MapDialogRect(H, int *);
API H GetDlgItem(H, int);
API int GetDlgCtrlID(H);
API H SendDlgItemMessageW(H, int, U, H, H);
API int CheckDlgButton(H, int, U);
API U IsDlgButtonChecked(H, int);
API int ChangeWindowMessageFilterEx(H, U, U, U *);
API U GetLastError(void);
API int DestroyWindow(H);
API H GetWindowLongPtrW(H, int);
API H SetWindowLongPtrW(H, int, H);
API H SendMessageW(H, U, H, H);

typedef H (*Subclass)(H, U, H, H, H, H);
API int SetWindowSubclass(H, Subclass, H, H);
API int GetWindowSubclass(H, Subclass, H, H *);
API int RemoveWindowSubclass(H, Subclass, H);
API H DefSubclassProc(H, U, H, H);
API H GetSystemMenu(H, int);
API int DeleteMenu(H, U, U);
API int IsMenu(H);
API int IsIconic(H);
API int GetAutoRotationState(U *);
API H SetParent(H, H);
API H GetParent(H);
API H GetAncestor(H, U);
API int IsChild(H, H);
API int GetKeyboardState(unsigned char *);
API short GetKeyState(int);
API int GetWindowRect(H, int *);
API U MapWindowPoints(H, H, int *, U);
API int IsZoomed(H);
API int GetMenuItemCount(H);
API U GetMenuItemID(H, int);
API int EnableMenuItem(H, U, U);

static U trace;
static H subclass(H h, U msg, H w, H l, H id, H data) {
    if (msg == 0x4010) {
        trace = trace * 10 + (U)id;
        if (id == 2 && (!RemoveWindowSubclass(h, subclass, id) ||
            SendMessageW(h, msg, 3, 0) != 0x1234567880000003ull))
            ExitProcess(10);
        if (id == 1 && data != 0x100000002ull)
            ExitProcess(11);
    }
    return DefSubclassProc(h, msg, w, l);
}

static H check_helpers(H h) {
    H data, menu = GetSystemMenu(h, 0);
    if (!IsMenu(menu) || GetSystemMenu(h, 0) != menu || GetMenuItemCount(menu) != 7 ||
        GetMenuItemID(menu, 6) != 0xf060 || EnableMenuItem(menu, 0xf060, 2) ||
        EnableMenuItem(menu, 6, 0x400) != 2 || !DeleteMenu(menu, 0xf010, 0) ||
        DeleteMenu(menu, 0xf010, 0) || GetMenuItemCount(menu) != 6 ||
        GetMenuItemID(menu, 1) != 0xf000 || !DeleteMenu(menu, 4, 0x400) ||
        GetMenuItemID(menu, 4) != 0xf060 || DeleteMenu(menu, 5, 0x400) ||
        GetMenuItemCount(menu) != 5 || GetSystemMenu(h, 1) || IsMenu(menu))
        ExitProcess(12);
    if (!SetWindowSubclass(h, subclass, 1, 0) || !SetWindowSubclass(h, subclass, 2, 0) ||
        !SetWindowSubclass(h, subclass, 1, 0x100000002ull) ||
        !GetWindowSubclass(h, subclass, 1, &data) || data != 0x100000002ull ||
        SendMessageW(h, 0x4010, 7, 0) != 0x1234567880000007ull || trace != 211 ||
        GetWindowSubclass(h, subclass, 2, &data) || !RemoveWindowSubclass(h, subclass, 1) ||
        RemoveWindowSubclass(h, subclass, 1))
        ExitProcess(13);
    return GetSystemMenu(h, 0);
}

static int count, destroyed, disabled, enabled, cancelled;
static H callback(H hwnd, U message, H w, H l) {
    if (message == 0x110) {
        ++count;
        if (GetDlgCtrlID(GetDlgItem(hwnd, 10)) != 10 || GetWindowLongPtrW(hwnd, 8) != (H)callback)
            ExitProcess(3);
        SetWindowLongPtrW(hwnd, 16, l);
        return 0;
    }
    if (message == 0x4010) {
        SetWindowLongPtrW(hwnd, 0, GetWindowLongPtrW(hwnd, 16) + w);
        return 1;
    }
    if (message == 0x1f) ++cancelled;
    if (message == 0x0a) {
        if (w) ++enabled;
        else ++disabled;
    }
    if (message == 2)
        ++destroyed;
    return 0;
}

API int SetDlgItemTextW(H, int, const uint16_t *);
API U GetDlgItemTextW(H, int, uint16_t *, int);
API H DialogBoxParamW(H, H, H, Proc, H);
API H DialogBoxIndirectParamW(H, const void *, H, Proc, H);
API int EndDialog(H, H);
API int PostMessageW(H, U, H, H);
API int IsWindowEnabled(H);
static H owner;
static H modal_proc(H h, U msg, H w, H l) {
    if (msg == 0x110) {
        if (IsWindowEnabled(owner)) ExitProcess(27);
        if (l == 0x100000006ull) {
            if (IsDlgButtonChecked(h, 11) || !CheckDlgButton(h, 11, 1) ||
                IsDlgButtonChecked(h, 11) != 1 || SendDlgItemMessageW(h, 11, 0xf0, 0, 0) != 1 ||
                !CheckDlgButton(h, 11, 0) || IsDlgButtonChecked(h, 11) ||
                CheckDlgButton(h, 99, 0) || IsDlgButtonChecked(h, 99)) ExitProcess(35);
            uint16_t text[5];
            if (!SetDlgItemTextW(h, 10, L"Test!") || GetDlgItemTextW(h, 10, text, 5) != 4 ||
                text[0] != 'T' || text[3] != 't' || text[4] || SetDlgItemTextW(h, 999, L"bad"))
                ExitProcess(34);
            char label[5];
            if (!SetDlgItemTextA(h, 10, "Hello") || GetDlgItemTextA(h, 10, label, 5) != 4 ||
                label[0] != 'H' || label[3] != 'l' || label[4] ||
                SendDlgItemMessageA(h, 10, 0x0e, 0, 0) != 5)
                ExitProcess(36);
        }
        if (l == 77) {
            int rect[4];
            if (!GetWindowRect(GetDlgItem(h, 10), rect) ||
                rect[2] <= rect[0] || rect[3] <= rect[1]) ExitProcess(32);
        }
        if (!l) return PostMessageW(h, 0x100, 13, 0);
        if (!EndDialog(h, l) || !GetWindowLongPtrW(h, 8)) ExitProcess(28);
        return 1;
    }
    if (msg == 0x111 && w == 1) return EndDialog(h, 0);
    return 0;
}

void mainCRTStartup(void) {
    H cc = LoadLibraryA("comctl32.dll");
    static const char *names[] = {"InitCommonControls", "SetWindowSubclass",
                                  "GetWindowSubclass", "RemoveWindowSubclass", "DefSubclassProc"};
    for (H i = 0; i < 5; i++) {
        H proc = GetProcAddress(cc, names[i]);
        if (!proc || proc != GetProcAddress(cc, (const char *)(i ? 409 + i : 17)))
            ExitProcess(41 + i);
    }
    U rotation = 0;
    if (GetAutoRotationState(0) || !GetAutoRotationState(&rotation) || rotation != 0x30)
        ExitProcess(25);
    H module = GetModuleHandleA(0);
    static const uint16_t classic[] = {
        0, 0x8008, 0, 0, 1, 0, 0, 140, 80, 0, 0, 0,
        0, 0x5000, 0, 0, 10, 10, 80, 12, 10, 0xffff, 0x82, 'T', 0, 0
    };
    H first = CreateDialogIndirectParamW(module, classic, 0, callback, 0x1234567880000000ull);
    if (!first || count != 1 || IsIconic(first) || IsZoomed(first))
        ExitProcess(1);
    U filter[] = {4, 17};
    if (ChangeWindowMessageFilterEx(first, 0x401, 1, filter) || GetLastError() != 87 ||
        filter[1] != 17) ExitProcess(36);
    filter[0] = 8;
    if (ChangeWindowMessageFilterEx(first, 0x401, 1, filter) || GetLastError() != 50 ||
        filter[1] || ChangeWindowMessageFilterEx(0, 0x401, 1, 0) || GetLastError() != 1400)
        ExitProcess(37);
    int rect[4], points[4] = {-13, 17, 7, 25};
    if (!GetWindowRect(first, rect) ||
        MapWindowPoints(first, 0, points, 2) != (((U)rect[0] & 0xffff) | ((U)rect[1] << 16)) ||
        points[0] != rect[0] - 13 || points[1] != rect[1] + 17 ||
        points[2] != rect[0] + 7 || points[3] != rect[1] + 25)
        ExitProcess(20);
    MapWindowPoints(1, first, points, 2);
    if (MapWindowPoints(first, 0x7ffffff0, points, 2) ||
        points[0] != -13 || points[1] != 17 || points[2] != 7 || points[3] != 25)
        ExitProcess(21);
    unsigned char keys[258];
    for (U i = 0; i < sizeof keys; ++i) keys[i] = 0xee;
    if (GetKeyboardState(0) || !GetKeyboardState(keys + 1) || keys[0] != 0xee || keys[257] != 0xee)
        ExitProcess(22);
    for (U i = 0; i < 256; ++i) {
        short k = GetKeyState(i);
        if (keys[i + 1] != ((k < 0 ? 0x80 : 0) | (k & 1)))
            ExitProcess(23);
    }
    owner = first;
    if (!IsWindowEnabled(first) || EndDialog(first, 9) ||
        DialogBoxIndirectParamW(module, classic, first, modal_proc, 0x100000005ull) != 0x100000005ull ||
        !IsWindowEnabled(first)) ExitProcess(29);
    if (DialogBoxIndirectParamW(module, classic, first, modal_proc, 0) ||
        !IsWindowEnabled(first)) ExitProcess(30);
    static const uint16_t warning[] = {
        1, 0xffff, 0, 0, 0, 0, 0, 0x80c8, 1, 0, 0, 140, 80, 0, 0, 0,
        0, 0, 0, 0, 3, 0x5002, 11, 8, 0, 0, 10, 0, 0xffff, 0x82, 0xffff, 0x7f03, 0
    };
    if (DialogBoxIndirectParamW(module, warning, first, modal_proc, 77) != 77 ||
        cancelled != 3 || disabled != 3 || enabled != 3) ExitProcess(31);
    if (DialogBoxParamW(module, 77, first, modal_proc, 0x100000006ull) != 0x100000006ull ||
        !IsWindowEnabled(first) || cancelled != 4 || disabled != 4 || enabled != 4 ||
        DialogBoxParamW(module, 99, first, modal_proc, 0) != UINTPTR_MAX || !IsWindowEnabled(first))
        ExitProcess(33);
    H menu = check_helpers(first);
    if (DialogBoxParamA(module, 77, first, modal_proc, 77) != 77 ||
        DialogBoxParamA(module, (H)"absent", first, modal_proc, 77) != UINTPTR_MAX)
        ExitProcess(37);
    H second = CreateDialogParamA(module, 77, first, callback, 0x600000123ull);
    if (!second || first == second || count != 2)
        ExitProcess(2);
    int units[4] = {-4, -8, 4, 8};
    if (!MapDialogRect(second, units) || units[0] != -units[2] || units[1] != -units[3] ||
        units[2] < 1 || units[3] < 1 || MapDialogRect(0, units) || MapDialogRect(second, 0))
        ExitProcess(38);
    H style = GetWindowLongPtrW(second, -16);
    if (SetParent(second, first) != 1 || GetParent(second) != first ||
        GetAncestor(second, 1) != first || GetAncestor(second, 2) != first ||
        !IsChild(first, second) || SetParent(first, second) ||
        SetParent(second, second) || GetWindowLongPtrW(second, -16) != style ||
        SetParent(second, 0) != first || GetParent(second) || IsChild(first, second) ||
        GetAncestor(second, 1) != 1)
        ExitProcess(24);
    if (SendMessageW(first, 0x4010, 8, 0) != 0x1234567880000008ull ||
        SendMessageW(second, 0x4010, 9, 0) != 0x60000012cull)
        ExitProcess(4);
    if (CreateDialogIndirectParamW(module, 0, 0, callback, 0) ||
        CreateDialogParamW(module, 99, 0, callback, 0))
        ExitProcess(5);
    if (!IsMenu(menu) || !DestroyWindow(second) || !DestroyWindow(first) || destroyed != 2 || IsMenu(menu))
        ExitProcess(6);
    H heap = GetProcessHeap();
    uint16_t *copy = HeapAlloc(heap, 0, sizeof classic);
    if (!copy)
        ExitProcess(7);
    for (U i = 0; i < sizeof classic / sizeof *copy; ++i)
        copy[i] = classic[i];
    copy[1] |= 0x2000; // WS_MINIMIZE
    H third = CreateDialogIndirectParamW(module, copy, 0, callback, 0);
    if (!third || count != 3 || !IsIconic(third) || IsZoomed(third) || !DestroyWindow(third))
        ExitProcess(8);
    copy[1] = 0x8108; // WS_POPUP | WS_MAXIMIZE | WS_SYSMENU
    H fourth = CreateDialogIndirectParamW(module, copy, 0, callback, 0);
    if (!fourth || count != 4 || IsIconic(fourth) || !IsZoomed(fourth) ||
        !DestroyWindow(fourth) || !HeapFree(heap, 0, copy))
        ExitProcess(9);
    H outer = CreateDialogIndirectParamW(module, classic, 0, callback, 0);
    H inner = CreateDialogIndirectParamW(module, classic, 0, callback, 0);
    if (!outer || !inner || SetParent(inner, outer) != 1 || !DestroyWindow(outer) || destroyed != 6)
        ExitProcess(26);
    H wc[10] = {80, (H)custom_frame, 32ull << 32, module, 0, 0, 16, 0, (H)L"AppDialog", 0};
    if (!RegisterClassExW(wc)) ExitProcess(39);
    H custom = CreateDialogParamA(module, 78, 0, custom_dialog, 42);
    if (!custom || custom_seen != 2 || !DestroyWindow(custom)) ExitProcess(40);
    // The dialog class of a narrow program: its title stays readable.
    wc[8] = (H)"NarrowDialog";
    if (!RegisterClassExA(wc)) ExitProcess(50);
    custom_seen = 0;
    H narrow = CreateDialogParamA(module, 79, 0, custom_dialog, 42);
    char title[20] = "";
    if (!narrow || !SetWindowTextA(narrow, "Settings") || GetWindowTextA(narrow, title, 20) != 8) ExitProcess(51);
    for (int i = 0; i < 9; ++i)
        if (title[i] != "Settings"[i]) ExitProcess(52);
    uint16_t wide[20];
    if (GetWindowTextW(narrow, wide, 20) != 8 || wide[0] != 'S' || wide[7] != 's' || !DestroyWindow(narrow)) ExitProcess(53);
    ExitProcess(0);
}
