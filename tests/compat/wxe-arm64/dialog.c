// SPDX-License-Identifier: MIT
// ARM64 resource and message checks adapted from windows_modeless.c.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef H (*Proc)(H, U, H, H);
typedef struct {
    H hwnd;
    U message;
    H w, l;
    U time;
    int x, y;
    U reserved;
} Message;
_Static_assert(sizeof(Message) == 48, "MSG64 ABI");

#define API __declspec(dllimport)
API H GetModuleHandleA(const char *);
API __declspec(noreturn) void ExitProcess(U);
API H CreateDialogParamW(H, H, H, Proc, H);
API H CreateDialogParamA(H, H, H, Proc, H);
API H DialogBoxParamW(H, H, H, Proc, H);
API H DialogBoxParamA(H, H, H, Proc, H);
API int EndDialog(H, H);
API int IsDialogMessageW(H, const Message *);
API int IsDialogMessageA(H, const Message *);
API int DestroyWindow(H);
API int SetDlgItemInt(H, int, U, int);
API U GetDlgItemInt(H, int, int *, int);
API int CheckDlgButton(H, int, U);
API U IsDlgButtonChecked(H, int);
API H SendDlgItemMessageW(H, int, U, H, H);
API int GetObjectW(H, int, void *);
API int SetDlgItemTextW(H, int, const uint16_t *);
API U GetDlgItemTextW(H, int, uint16_t *, int);
API int SetDlgItemTextA(H, int, const char *);
API U GetDlgItemTextA(H, int, char *, int);

API H LoadMenuW(H, H);
API H LoadMenuA(H, H);
API H GetSubMenu(H, int);
API int GetMenuItemCount(H);
API U GetMenuItemID(H, int);
API int DestroyMenu(H);
API int IsMenu(H);
API H LoadAcceleratorsW(H, H);
API int CopyAcceleratorTableW(H, void *, int);
API int TranslateAcceleratorW(H, H, const Message *);
API int DestroyAcceleratorTable(H);

static H initialized, command;
static H callback(H h, U msg, H w, H l) {
    if (msg == 0x110) { // WM_INITDIALOG
        initialized = l;
        if (l & 1) {
            if (!EndDialog(h, l)) ExitProcess(28);
            return 1;
        }
    }
    if (msg == 0x111) { // WM_COMMAND
        command = w;
        return 1;
    }
    return 0;
}

static void accelerators(H module, H h, int ansi) {
    H menu = ansi ? LoadMenuA(module, 80) : LoadMenuW(module, 80);
    H file = GetSubMenu(menu, 0);
    if (!menu || !file || GetMenuItemCount(menu) != 1 || GetMenuItemCount(file) != 3 ||
        GetMenuItemID(file, 0) != 301 || GetMenuItemID(file, 2) != 302) ExitProcess(65);
    if (LoadAcceleratorsW(module, 77)) ExitProcess(60); // RT_DIALOG only
    H table = LoadAcceleratorsW(module, 79);
    if (!table || CopyAcceleratorTableW(table, 0, 0) != 2) ExitProcess(61);
    Message key = {h, 0x100, 0x71}; // WM_KEYDOWN, F2
    command = 0;
    if (!TranslateAcceleratorW(h, table, &key) || command != (0x10000 | GetMenuItemID(file, 0))) ExitProcess(62);
    key.message = 0x102; // WM_CHAR
    key.w = 'q';
    if (!TranslateAcceleratorW(h, table, &key) || command != (0x10000 | GetMenuItemID(file, 2))) ExitProcess(63);
    if (!DestroyAcceleratorTable(table)) ExitProcess(64);
    if (!DestroyMenu(menu) || IsMenu(file)) ExitProcess(66);
}

static void modeless(H h, H param, int ansi) {
    if (!h || initialized != param) ExitProcess(31);
    accelerators(GetModuleHandleA(0), h, ansi);
    uint16_t text[6];
    char label[5];
    if (!SetDlgItemTextW(h, 10, L"Test!") || GetDlgItemTextW(h, 10, text, 5) != 4 ||
        text[0] != 'T' || text[3] != 't' || text[4] || SetDlgItemTextW(h, 999, L"bad"))
        ExitProcess(34);
    if (!SetDlgItemTextA(h, 10, "Hello") || GetDlgItemTextA(h, 10, label, 5) != 4 ||
        label[0] != 'H' || label[3] != 'l' || label[4] ||
        GetDlgItemTextW(h, 10, text, 6) != 5 || text[4] != 'o' || text[5])
        ExitProcess(36);

    int valid = 1;
    if (GetDlgItemInt(h, 10, &valid, 0) || valid) ExitProcess(49);
    if (!SetDlgItemInt(h, 10, 0x80000000u, 1) ||
        GetDlgItemInt(h, 10, &valid, 1) != 0x80000000u || !valid) ExitProcess(50);
    if (!SetDlgItemInt(h, 10, 0xffffffffu, 0) ||
        GetDlgItemInt(h, 10, &valid, 0) != 0xffffffffu || !valid) ExitProcess(51);
    if (GetDlgItemInt(h, 10, &valid, 1) || valid) ExitProcess(52);
    if (!CheckDlgButton(h, 13, 1) || IsDlgButtonChecked(h, 13) != 1 ||
        CheckDlgButton(h, 13, 3) || !CheckDlgButton(h, 13, 0) ||
        IsDlgButtonChecked(h, 13)) ExitProcess(53);

    static Message key;
    key.hwnd = h;
    key.message = 0x100;
    key.w = 13;
    command = 0;
    if (!IsDialogMessageW(h, &key) || command != 1) ExitProcess(37);
    key.w = 27;
    if (!IsDialogMessageA(h, &key) || command != 2) ExitProcess(38);
    key.message = 0x12; // WM_QUIT must reach the outer message loop.
    if (IsDialogMessageW(h, &key) || IsDialogMessageA(h, &key)) ExitProcess(39);
    if (!DestroyWindow(h)) ExitProcess(40);
}

static void images(H module) {
    enum { STM_GETICON = 0x171, STM_GETIMAGE = 0x173, IMAGE_BITMAP = 0, IMAGE_ICON = 1 };
    H h = CreateDialogParamW(module, 78, 0, callback, 0);
    if (!h) ExitProcess(43);
    H bitmap = SendDlgItemMessageW(h, 11, STM_GETIMAGE, IMAGE_BITMAP, 0);
    int info[8]; // Win64 BITMAP
    if (!bitmap || GetObjectW(bitmap, sizeof info, info) != sizeof info ||
        info[1] != 2 || info[2] != 1) ExitProcess(44);
    H icon = SendDlgItemMessageW(h, 12, STM_GETIMAGE, IMAGE_ICON, 0);
    if (!icon || SendDlgItemMessageW(h, 12, STM_GETICON, 0, 0) != icon) ExitProcess(45);
    if (SendDlgItemMessageW(h, 11, STM_GETICON, 0, 0) ||
        SendDlgItemMessageW(h, 12, STM_GETIMAGE, IMAGE_BITMAP, 0)) ExitProcess(46);
    if (!DestroyWindow(h)) ExitProcess(47);
    // The control owns its template bitmap. The shared icon remains cached.
    if (GetObjectW(bitmap, sizeof info, info)) ExitProcess(48);
}

API int ChooseColorW(void *);
API int ChooseColorA(void *);
API int ChooseFontW(void *);
API int ChooseFontA(void *);
API int GetOpenFileNameW(void *);
API int GetOpenFileNameA(void *);
API int GetSaveFileNameW(void *);
API int GetSaveFileNameA(void *);
API U CommDlgExtendedError(void);

static H seen;
static H accept(H h, U msg, H w, H l) {
    if (msg == 0x110) {
        seen = l;
        EndDialog(h, 1);
    }
    return 0;
}

static void common_dialogs(void) {
    if (GetOpenFileNameW(0) || CommDlgExtendedError() != 1 ||
        GetSaveFileNameW(0) || CommDlgExtendedError() != 1 ||
        GetOpenFileNameA(0) || CommDlgExtendedError() != 1 ||
        GetSaveFileNameA(0) || CommDlgExtendedError() != 1) ExitProcess(54);
    if (ChooseColorA(0) || ChooseFontA(0)) ExitProcess(55);
    struct {
        U size;
        H owner, module;
        U color, *custom, flags;
        H data;
        Proc hook;
        H name;
    } color = {sizeof color, 0, 0, 0x123456, 0, 0x11, 0, accept, 0};
    if (!ChooseColorW(&color) || seen != (H)&color || color.color != 0x123456) ExitProcess(56);
    U logfont[23] = {0};
    struct {
        U size;
        H owner, dc;
        void *font;
        int points;
        U flags, color;
        H data;
        Proc hook;
        H name, module, style;
        U type;
        int least, most;
    } font = {sizeof font, 0, 0, logfont, 0, 8, 0, 0, accept};
    if (!ChooseFontW(&font) || seen != (H)&font || font.points <= 0) ExitProcess(57);
}

void mainCRTStartup(void) {
    H module = GetModuleHandleA(0);
    if (!module || CreateDialogParamW(module, 99, 0, callback, 0) ||
        DialogBoxParamA(module, (H)"absent", 0, callback, 0) != UINTPTR_MAX)
        ExitProcess(30);
    modeless(CreateDialogParamW(module, 77, 0, callback, 0x100000006ull), 0x100000006ull, 0);
    modeless(CreateDialogParamA(module, 77, 0, callback, 0x200000008ull), 0x200000008ull, 1);
    if (DialogBoxParamW(module, 77, 0, callback, 0x100000007ull) != 0x100000007ull ||
        DialogBoxParamA(module, 77, 0, callback, 77) != 77)
        ExitProcess(41);
    images(module);
    common_dialogs();
    ExitProcess(42);
}
