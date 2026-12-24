// SPDX-License-Identifier: MIT
// Keys of the number pad in a window. Press, with Num Lock on: 7 5 , / + and
// then Num Lock and 7. The exit code is the number of the first wrong step.
typedef unsigned U;
typedef unsigned short W;
typedef unsigned long long H;
#define API __declspec(dllimport) __stdcall
typedef struct { U style; void *proc; int extra[2]; H instance, icon, cursor, brush; const W *menu, *name; } Class;
typedef struct { H window; U message; H w; long long l; U time; int x, y; } Message;
API W RegisterClassW(const Class *);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API long long DefWindowProcW(H, U, H, long long);
API int GetMessageW(Message *, H, U, U);
API int TranslateMessage(const Message *);
API long long DispatchMessageW(const Message *);
API H SetTimer(H, H, U, void *);
API short GetKeyState(int);
API __declspec(noreturn) void ExitProcess(U);
void mainCRTStartup(void) {
    // Virtual key, character (0: none), scan code
    static const U keys[][3] = {{0x67, '7', 0x47}, {0x65, '5', 0x4c}, {0x6e, ',', 0x53}, {0x6f, '/', 0x35},
                                {0x6b, '+', 0x4e}, {0x90, 0, 0x45}, {0x24, 0, 0x47}};
    enum { COUNT = sizeof keys / sizeof *keys };
    static const Class class = {.proc = DefWindowProcW, .name = L"NumberPad"};
    U step = 0;
    if (!RegisterClassW(&class)) ExitProcess(101);
    H window = CreateWindowExW(0, L"NumberPad", L"Number pad", 0x10cf0000, 100, 100, 400, 200, 0, 0, 0, 0);
    if (!window || !SetTimer(window, 1, 45000, 0)) ExitProcess(102);
    if (!(GetKeyState(0x90) & 1)) ExitProcess(103);
    Message m;
    while (GetMessageW(&m, 0, 0, 0) > 0) {
        if (m.message == 0x113) ExitProcess(50 + step);
        if (m.message == 0x100) {
            if (m.w != keys[step][0] || ((U)m.l >> 16 & 255) != keys[step][2]) ExitProcess(step + 1);
            if (!keys[step][1]) ++step;
        } else if (m.message == 0x102) {
            if (m.w != keys[step][1]) ExitProcess(20 + step);
            ++step;
        }
        if (step == COUNT) ExitProcess(GetKeyState(0x90) & 1 ? 104 : 0);
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    ExitProcess(105);
}
