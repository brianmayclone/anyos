// SPDX-License-Identifier: MIT
// Type b, Up, F5, c without Enter. Only the two lines below should appear.
typedef unsigned U;
#define I __declspec(dllimport)
I __declspec(noreturn) void __stdcall ExitProcess(U);
I U __stdcall GetStdHandle(U);
I int __stdcall WriteFile(U, const char *, U, U *, void *);
I int _getch(void);
#define CHECK(test) do { if (!(test)) ExitProcess(__LINE__); } while (0)

static void message(const char *text, U size) {
    U n = 0;
    CHECK(WriteFile(GetStdHandle((U)-11), text, size, &n, 0) && n == size);
}

void mainCRTStartup(void) {
    static const char ready[] = "GETCH32 ready\r\n", done[] = "GETCH32 ok\r\n";
    message(ready, sizeof ready - 1);
    CHECK(_getch() == 'b');
    CHECK(_getch() == 0xe0);
    CHECK(_getch() == 0x48);
    CHECK(_getch() == 0);
    CHECK(_getch() == 0x3f);
    CHECK(_getch() == 'c');
    message(done, sizeof done - 1);
    ExitProcess(0);
}
