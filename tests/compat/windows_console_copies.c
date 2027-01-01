// SPDX-License-Identifier: MIT
// A copy of a standard handle is a console if, and only if, the original is
// one, and it keeps its direction. Run it in a terminal and from the desktop.
#include <stdint.h>
typedef unsigned U;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(H) GetStdHandle(U);
API(U) GetFileType(H);
API(int) DuplicateHandle(H, H, H, H *, U, int, U);
API(int) CloseHandle(H);
API(int) GetConsoleMode(H, U *);
API(int) GetConsoleScreenBufferInfo(H, void *);
API(int) GetNumberOfConsoleInputEvents(H, U *);
API(__declspec(noreturn) void) ExitProcess(U);

static U answers(H h) {
    short screen[11];
    U n;
    return GetFileType(h) | (GetConsoleMode(h, &n) ? 16 : 0) | (GetConsoleScreenBufferInfo(h, screen) ? 32 : 0)
        | (GetNumberOfConsoleInputEvents(h, &n) ? 64 : 0);
}

// The exit code names the first wrong stream: 1 to 3 for a copy, 4 to 6 for a
// copy of a copy, 7 to 9 if there is no copy.
void mainCRTStartup(void) {
    const H self = (H)-1;
    for (U i = 0; i < 3; ++i) {
        const H original = GetStdHandle(-10u - i);
        const U expected = answers(original);
        H copy, second;
        if (!DuplicateHandle(self, original, self, &copy, 0, 0, 2)) ExitProcess(7 + i);
        if (answers(copy) != expected) ExitProcess(1 + i);
        if (!DuplicateHandle(self, copy, self, &second, 0, 0, 2)) ExitProcess(7 + i);
        if (answers(second) != expected) ExitProcess(4 + i);
        CloseHandle(second), CloseHandle(copy);
    }
    ExitProcess(0);
}
