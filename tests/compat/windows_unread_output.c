// SPDX-License-Identifier: MIT
// Writes lines until it learns that the next program of the pipeline has ended.
// Exit code: the error, or 1000 if no write failed.
typedef unsigned U;
typedef __UINTPTR_TYPE__ P;
#define I __declspec(dllimport)
I P __stdcall GetStdHandle(U);
I int __stdcall WriteFile(P, const void *, U, U *, void *);
I U __stdcall GetLastError(void);
I __declspec(noreturn) void __stdcall ExitProcess(U);

void mainCRTStartup(void) {
    P output = GetStdHandle(-11), errors = GetStdHandle(-12);
    U done, error = 1000;
    for (U i = 0; i < 2000000; ++i) {
        done = 7;
        if (!WriteFile(output, "line\n", 5, &done, 0)) {
            error = done ? 1001 : GetLastError();
            break;
        }
    }
    char text[] = "windows writer 0000\n";
    for (U i = 0, v = error; i < 4; ++i, v /= 10) text[18 - i] = '0' + v % 10;
    WriteFile(errors, text, sizeof(text) - 1, &done, 0);
    ExitProcess(error);
}
