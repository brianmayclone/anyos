// SPDX-License-Identifier: MIT
// Names of controls and dialogs through GetClassNameA/W and RealGetWindowClassW.
// Exit 0, or 10 * (number of the control + 1) + the step that failed.
typedef unsigned long long W;
typedef unsigned short C;
__declspec(dllimport) void ExitProcess(unsigned);
__declspec(dllimport) W GetModuleHandleW(const C *);
__declspec(dllimport) W CreateWindowExW(unsigned, const C *, const C *, unsigned, int, int, int, int, W, W, W, void *);
__declspec(dllimport) W CreateDialogIndirectParamW(W, const void *, W, W (*)(W, unsigned, W, W), W);
__declspec(dllimport) int DestroyWindow(W);
__declspec(dllimport) int GetClassNameA(W, char *, int);
__declspec(dllimport) int GetClassNameW(W, C *, int);
__declspec(dllimport) unsigned RealGetWindowClassW(W, C *, unsigned);
int _fltused;

static W procedure(W h, unsigned m, W w, W l) { return (void)h, (void)w, (void)l, m == 0x110; }
static int same(const C *a, const C *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int check(W h, const C *name) {
    C wide[64];
    char text[64];
    int n = 0;
    while (name[n]) ++n;
    if (!h) return 1;
    if (GetClassNameW(h, wide, 64) != n || !same(wide, name)) return 2;
    if (GetClassNameA(h, text, 64) != n) return 3;
    for (int i = 0; i <= n; ++i) if (text[i] != (char)name[i]) return 4;
    if (RealGetWindowClassW(h, wide, 64) != (unsigned)n || !same(wide, name)) return 5;
    // A short buffer gets the start of the name.
    if (GetClassNameW(h, wide, 4) != 3 || wide[2] != name[2] || wide[3]) return 6;
    return 0;
}

void mainCRTStartup(void) {
    // Asked for in another case, reported as the class was registered.
    static const struct { const C *ask, *name; unsigned style; } controls[] = {
        {L"BUTTON", L"Button", 0}, {L"static", L"Static", 0}, {L"EDIT", L"Edit", 0},
        {L"combobox", L"ComboBox", 3}, {L"SYSLISTVIEW32", L"SysListView32", 1},
        {L"systabcontrol32", L"SysTabControl32", 0}, {L"MSCTLS_PROGRESS32", L"msctls_progress32", 0},
    };
    struct __attribute__((packed, aligned(4))) {
        unsigned style, extended; C count; short x, y, w, h; C menu, cls, title;
    } frame = {.style = 0x80c80000, .w = 200, .h = 100};
    W parent = CreateDialogIndirectParamW(GetModuleHandleW(0), &frame, 0, procedure, 0);
    int bad = check(parent, L"#32770");
    if (bad) ExitProcess(bad);
    for (unsigned i = 0; i < sizeof controls / sizeof *controls; ++i) {
        W h = CreateWindowExW(0, controls[i].ask, L"text", 0x50000000 | controls[i].style,
                              4, 4, 80, 24, parent, 100 + i, 0, 0);
        if ((bad = check(h, controls[i].name))) ExitProcess(10 * (i + 1) + (unsigned)bad);
        DestroyWindow(h);
    }
    DestroyWindow(parent);
    ExitProcess(0);
}
