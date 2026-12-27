// SPDX-License-Identifier: MIT
// EM_GETLINECOUNT, EM_LINELENGTH and EM_GETLINE, wide and ANSI, also while the
// control is hidden. The exit code is 0 or the number of the line.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define C __stdcall
typedef struct { U style; H(C *proc)(H, U, H, H); int cls, wnd; H inst, icon, cursor, brush; const W *menu, *name; } WC;
API void C ExitProcess(U);
API W C RegisterClassW(const WC *);
API H C DefWindowProcW(H, U, H, H);
API H C GetModuleHandleW(const W *);
API H C CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API H C SendMessageW(H, U, H, H);
API H C SendMessageA(H, U, H, H);
API int C SetWindowTextW(H, const W *);
API int C ShowWindow(H, int);
#define CHECK(ok) do { if (!(ok)) ExitProcess(__LINE__); } while (0)
enum { REPLACE = 0xc2, SELECT = 0xb1, COUNT = 0xba, INDEX = 0xbb, LENGTH = 0xc1, LINE = 0xc4 };

static void check(H edit) {
    CHECK(SetWindowTextW(edit, L""));
    CHECK(SendMessageW(edit, COUNT, 0, 0) == 1 && !SendMessageW(edit, LENGTH, 0, 0));
    SendMessageW(edit, REPLACE, 0, (H)L"Folder:\r\n");
    H next = SendMessageW(edit, INDEX, 1, 0);
    CHECK(SendMessageW(edit, COUNT, 0, 0) == 2 && next == 9);
    SendMessageW(edit, SELECT, next, (H)next);
    SendMessageW(edit, REPLACE, 0, (H)L"  C:\\Pr\u00f6be\r\n\r\nend");
    CHECK(SendMessageW(edit, COUNT, 0, 0) == 4);
    static const int lengths[] = {7, 10, 0, 3};
    for (H i = 0; i < 4; ++i) CHECK((int)SendMessageW(edit, LENGTH, SendMessageW(edit, INDEX, i, 0), 0) == lengths[i]);
    CHECK(SendMessageW(edit, LENGTH, 3, 0) == 7 && !SendMessageW(edit, LENGTH, 1000, 0));
    union { W size, wide[16]; unsigned char narrow[16]; } text = {.size = 15};
    CHECK(SendMessageW(edit, LINE, 1, (H)&text) == 10 && text.wide[2] == 'C' && text.wide[7] == 0xf6);
    text.size = 4;
    text.wide[4] = 77;
    CHECK(SendMessageW(edit, LINE, 0, (H)&text) == 4 && text.wide[3] == 'd' && text.wide[4] == 77);
    text.size = 15;
    CHECK(SendMessageA(edit, LINE, 3, (H)&text) == 3 && text.narrow[0] == 'e' && text.narrow[2] == 'd');
    CHECK(!SendMessageW(edit, LINE, 9, (H)&text));
}

void mainCRTStartup(void) {
    H instance = GetModuleHandleW(0);
    WC c = {.proc = DefWindowProcW, .inst = instance, .brush = 6, .name = L"EditLines"};
    CHECK(RegisterClassW(&c));
    H top = CreateWindowExW(0, c.name, L"Lines", 0x00cf0000, 60, 60, 300, 200, 0, 0, instance, 0);
    CHECK(top);
    H edit = CreateWindowExW(0, L"EDIT", L"", 0x40200044, 10, 10, 200, 100, top, 0, instance, 0);
    CHECK(edit);
    check(edit);
    ShowWindow(edit, 5);
    check(edit);
    ExitProcess(0);
}
