// SPDX-License-Identifier: MIT
// A main window that names no icon, or a main dialog if the file is called
// "*dialog.exe".
// The Dock shows the blue icon of this file. A key press sets the red one with
// WM_SETICON. Exit 0: closed by the user after that.
typedef unsigned U;
typedef unsigned short W;
#ifdef _WIN64
typedef unsigned long long P;
typedef long long S;
#else
typedef U P;
typedef int S;
#endif
#define API __declspec(dllimport)
API void __stdcall ExitProcess(U);
API P __stdcall GetModuleHandleW(const W *);
API W *__stdcall GetCommandLineW(void);
API P __stdcall LoadIconW(P, const W *);
API U __stdcall GetLastError(void);
API void __stdcall SetLastError(U);
API W __stdcall RegisterClassW(const void *);
API P __stdcall CreateWindowExW(U, const W *, const W *, U, int, int, int, int, P, P, P, void *);
API S __stdcall DefWindowProcW(P, U, P, S);
API S __stdcall SendMessageW(P, U, P, S);
API int __stdcall GetMessageW(void *, P, U, U);
API S __stdcall DispatchMessageW(const void *);
API int __stdcall TranslateMessage(const void *);
API void __stdcall PostQuitMessage(int);
API S __stdcall DialogBoxIndirectParamW(P, const void *, P, S(__stdcall *)(P, U, P, S), S);
API int __stdcall EndDialog(P, S);

static P module;
static int answers;
static void red(P window) {
    const S icon = (S)LoadIconW(module, (const W *)2);
    answers = icon && SendMessageW(window, 0x7f, 1, 0) == 0 && SendMessageW(window, 0x80, 1, icon) == 0 &&
              SendMessageW(window, 0x7f, 1, 0) == icon && SendMessageW(window, 0x7f, 0, 0) == 0;
}
static S __stdcall window_proc(P window, U message, P w, S l) {
    if (message == 0x100) red(window);
    if (message == 2) PostQuitMessage(0);
    return DefWindowProcW(window, message, w, l);
}
static S __stdcall dialog_proc(P window, U message, P w, S l) {
    (void)l;
    if (message == 0x111 && (w & 0xffff) == 1) return red(window), 1; // Enter
    if (message == 0x10 || (message == 0x111 && (w & 0xffff) == 2)) return EndDialog(window, 7), 1;
    return message == 0x110;
}
// DLGTEMPLATE: WS_POPUP, WS_CAPTION, WS_SYSMENU and WS_VISIBLE, no controls.
static const _Alignas(4) W dialog[] = {0, 0x90c8, 0, 0, 0, 40, 40, 160, 60, 0, 0,
                                      'P', 'r', 'o', 'g', 'r', 'a', 'm', ' ', 'i', 'c', 'o', 'n', 0};

void start(void) {
    module = GetModuleHandleW(0);
    const W *line = GetCommandLineW();
    int in_dialog = 0;
    for (; *line; ++line) in_dialog |= line[0] == 'd' && line[1] == 'i' && line[2] == 'a' && line[3] == 'l';
    if (in_dialog) ExitProcess(DialogBoxIndirectParamW(module, dialog, 0, dialog_proc, 0) == 7 && answers ? 0 : 1);
    struct {
        U style;
        S(__stdcall *proc)(P, U, P, S);
        int class_extra, window_extra;
        P module, icon, cursor, brush;
        const W *menu, *name;
    } kind = {0, window_proc, 0, 0, module, 0, 0, 6, 0, L"ProgramIcon"};
    if (!RegisterClassW(&kind)) ExitProcess(2);
    SetLastError(77);
    P window = CreateWindowExW(0, kind.name, L"Program icon", 0x10cf0000, 200, 150, 360, 200, 0, 0, module, 0);
    if (!window) ExitProcess(3);
    if (GetLastError() == 1814 || GetLastError() == 15106) ExitProcess(4); // the search is not reported
    P message[8];
    while (GetMessageW(message, 0, 0, 0) > 0) {
        TranslateMessage(message);
        DispatchMessageW(message);
    }
    ExitProcess(answers ? 0 : 5);
}
