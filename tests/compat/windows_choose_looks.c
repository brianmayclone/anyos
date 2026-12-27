// SPDX-License-Identifier: MIT
// The dialogs for a color and a font, answered by their hook. With an argument
// they stay open for a look. Exit code 0, or the line that failed.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t H;
typedef uint32_t U;
typedef H (__stdcall *Hook)(H, U, H, H);
typedef struct { U size; H owner, module; U color, *custom, flags; H data; Hook hook; const void *template; } Color;
typedef struct { int height, width, escape, turn, weight; unsigned char italic, underline, strikeout, rest[5]; wchar_t face[32]; } Font;
typedef struct { int height, width, escape, turn, weight; unsigned char italic, underline, strikeout, rest[5]; char face[32]; } FontA;
typedef struct { U size; H owner, dc; void *font; int points; U flags, color; H data; Hook hook; const void *template; H module; void *style; uint16_t type, pad; int least, most; } Choice;
_Static_assert(sizeof(Color) == (sizeof(H) == 8 ? 72 : 36) && sizeof(Choice) == (sizeof(H) == 8 ? 104 : 60) && sizeof(Font) == 92, "layout");
API(__declspec(noreturn) void) ExitProcess(U);
API(char *) GetCommandLineA(void);
API(int) ChooseColorA(Color *);
API(int) ChooseColorW(Color *);
API(int) ChooseFontA(Choice *);
API(int) ChooseFontW(Choice *);
API(H) SendDlgItemMessageW(H, int, U, H, H);
API(int) SetDlgItemInt(H, int, U, int);
API(U) GetDlgItemInt(H, int, int *, int);
API(H) GetDlgItem(H, int);
API(int) PostMessageW(H, U, H, H);
API(H) SendMessageW(H, U, H, H);
API(int) lstrcmpiW(const wchar_t *, const wchar_t *);
API(int) lstrcmpA(const char *, const char *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { RED = 0x2d4, CUSTOM_ADD = 0x2d3, FACE = 0x470, STYLE, SIZE, SIZES };
static int step, look, asked;
static void press(H h, int id) { if (!look) PostMessageW(h, 0x111, (H)id, GetDlgItem(h, id)); }
static void pick(H h, int id, const wchar_t *text) {
    const int at = (int)SendDlgItemMessageW(h, id, 0x1a2, (H)-1, (H)text); // LB_FINDSTRINGEXACT
    CHECK(at >= 0 && (int)SendDlgItemMessageW(h, id, 0x186, (H)at, 0) >= 0);
    SendMessageW(h, 0x111, (H)id | 0x10000, GetDlgItem(h, id)); // LBN_SELCHANGE
}
static H __stdcall answer(H h, U m, H w, H l) {
    (void)w;
    if (m != 0x110) return 0; // WM_INITDIALOG
    ++asked;
    switch (step) {
    case 1:
        CHECK(((Color *)l)->data == 5 && GetDlgItemInt(h, RED, 0, 0) == 0x33 && GetDlgItemInt(h, RED + 2, 0, 0) == 0x11);
        SetDlgItemInt(h, RED + 1, 300, 0); // counts as 255
        SendMessageW(h, 0x111, CUSTOM_ADD, GetDlgItem(h, CUSTOM_ADD));
        press(h, 1);
        break;
    case 2: press(h, 2); break;
    case 3:
        CHECK(((Choice *)l)->data == 6 && GetDlgItemInt(h, SIZE, 0, 0) == 12 && SendDlgItemMessageW(h, STYLE, 0x188, 0, 0) == 2);
        pick(h, FACE, L"JetBrains Mono"), pick(h, STYLE, L"Bold Italic"), pick(h, SIZES, L"18");
        CHECK(GetDlgItemInt(h, SIZE, 0, 0) == 18);
        press(h, 1);
        break;
    case 4:
        CHECK((int)SendDlgItemMessageW(h, FACE, 0x1a2, (H)-1, (H)L"Inter") < 0); // no variable widths
        SetDlgItemInt(h, SIZE, 9, 0);
        press(h, 1);
        break;
    }
    return 0;
}
void mainCRTStartup(void) {
    const char *p = GetCommandLineA();
    for (; *p; ++p) if (p[0] == ' ' && p[1] == 'l') look = 1;
    U custom[16] = {0x102030};
    Color c = {.size = sizeof c, .color = 0x112233, .custom = custom, .flags = 0x11, .data = 5, .hook = answer};
    step = 1;
    CHECK(ChooseColorW(&c) && (look || (c.color == 0x11ff33 && custom[0] == 0x11ff33 && custom[1] == 0)));
    step = 2, c.color = 7;
    CHECK(!ChooseColorA(&c) && c.color == 7);
    c.size -= 4;
    CHECK(!ChooseColorW(&c) && asked == 2);

    // A 16 pixel letter height is 12 points at 96 dots per inch.
    Font f = {.height = -16, .weight = 700, .face = L"inter"};
    Choice n = {.size = sizeof n, .font = &f, .flags = 0x1 | 0x8 | 0x40 | 0x100, .data = 6, .hook = answer};
    step = 3;
    CHECK(ChooseFontW(&n));
    if (!look) {
        CHECK(!lstrcmpiW(f.face, L"JetBrains Mono") && f.height == -24 && f.weight == 700 && f.italic);
        CHECK(n.points == 180 && (n.type & 0x700) == 0x300 && (f.rest[4] & 3) == 1);
    }
    FontA a = {.height = -16, .weight = 400, .face = "Courier New"};
    char name[64] = {0};
    n = (Choice){.size = sizeof n, .font = &a, .flags = 0x1 | 0x8 | 0x40 | 0x80 | 0x4000, .hook = answer, .style = name};
    step = 4;
    CHECK(ChooseFontA(&n));
    CHECK(look || (!lstrcmpA(a.face, "Courier New") && a.height == -12 && a.weight == 400 && !a.italic && n.points == 90 && !lstrcmpA(name, "Regular")));
    n.flags |= 0x10; // a template of the program is not supported and must not pass for one
    CHECK(!ChooseFontA(&n) && asked == 4);
    ExitProcess(0);
}
