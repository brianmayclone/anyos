// SPDX-License-Identifier: MIT
// WXE PE32 uses UTF-8 for the ANSI code page.
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(unsigned);
API int LoadStringA(unsigned, unsigned, char *, int);

API unsigned ExpandEnvironmentStringsA(const char *, char *, unsigned);
API unsigned GetEnvironmentVariableA(const char *, char *, unsigned);

typedef unsigned U;
typedef int (__stdcall *Callback)(U, U, U, U);
API U CreateDialogParamA(U, const char *, U, Callback, U);
API int DialogBoxParamA(U, const char *, U, Callback, U);
API int DestroyWindow(U);
API int EndDialog(U, int);
API int SendDlgItemMessageA(U, int, U, U, U);

API U GetDC(U);
API int ReleaseDC(U, U);
API int TranslateCharsetInfo(U, U *, U);
API int GetTextExtentPoint32A(U, const char *, int, int *);
API int GetTextExtentPoint32W(U, const unsigned short *, int, int *);

static U initialized;
static int __stdcall init_dialog(U hwnd, U msg, U w, U param) {
    (void)w;
    if (msg == 0x110) {
        initialized = param;
        if (param == 42) EndDialog(hwnd, 17);
        return 1;
    }
    return 0;
}

void mainCRTStartup(void) {
    unsigned char text[6] = {0, 0, 0, 0, 0, '!'};
    if (LoadStringA(0, 39, (char *)text, 5) != 4 ||
        text[0] != 65 || text[1] != 195 || text[2] != 169 || text[3] != 66 || text[4] || text[5] != 33)
        ExitProcess(1);
    if (LoadStringA(0, 39, (char *)text, 3) != 1 || text[0] != 'A' || text[1])
        ExitProcess(2);
    if (LoadStringA(0, 39, (char *)text, 1) || text[0])
        ExitProcess(3);
    if (LoadStringA(0, 99, (char *)text, 5) || LoadStringA(0, 39, (char *)text, 0))
        ExitProcess(4);
    char temp[512], expanded[516];
    expanded[0] = '!';
    unsigned len = GetEnvironmentVariableA("TEMP", temp, sizeof(temp));
    if (!len || len >= sizeof(temp)) ExitProcess(5);
    const char *src = "%TEMP%/é";
    if (ExpandEnvironmentStringsA(src, 0, 0) != len + 4 ||
        ExpandEnvironmentStringsA(src, expanded, 1) != len + 4 || expanded[0] != '!' ||
        ExpandEnvironmentStringsA(src, expanded, sizeof(expanded)) != len + 4)
        ExitProcess(6);
    for (unsigned i = 0; i < len; ++i)
        if (temp[i] != expanded[i]) ExitProcess(7);
    for (unsigned i = 0; i < 4; ++i)
        if (expanded[len + i] != "/é"[i]) ExitProcess(8);
    U dialog = CreateDialogParamA(0, (const char *)101, 0, init_dialog, 41);
    if (!dialog || initialized != 41) ExitProcess(9);
    if (SendDlgItemMessageA(dialog, 201, 0x0e, 0, 0) != 4) ExitProcess(10);
    U info[8], bits = 1u << 17;
    if (!TranslateCharsetInfo(0, info, 1) || info[1] != 1252 || info[6] != 1 ||
        !TranslateCharsetInfo(1251, info, 2) || info[0] != 204 || info[6] != 4 ||
        !TranslateCharsetInfo((U)&bits, info, 4) || info[0] != 128 || info[1] != 932 ||
        TranslateCharsetInfo(12345, info, 2)) ExitProcess(13);
    U dc = GetDC(dialog);
    int a[2], w[2];
    if (!dc || !GetTextExtentPoint32A(dc, "AéB", 3, a) ||
        !GetTextExtentPoint32W(dc, L"Aé", 2, w) || a[0] <= 0 ||
        a[0] != w[0] || a[1] != w[1] || !ReleaseDC(dialog, dc)) ExitProcess(14);
    if (!DestroyWindow(dialog)) ExitProcess(11);
    if (DialogBoxParamA(0, "PROMPT", 0, init_dialog, 42) != 17 || initialized != 42)
        ExitProcess(12);
    ExitProcess(0);
}
