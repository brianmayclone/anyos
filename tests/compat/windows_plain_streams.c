// SPDX-License-Identifier: MIT
// A console program between pipes or files. It says what its streams are and
// copies its input, which must arrive once and unchanged:
//   printf 'a\r\nb\n' | wxe run -- /tmp/plain.exe | cat
//   wxe run -- /tmp/plain.exe < in > out
// In a terminal it prints "console console". The exit code is 0, or the
// number of the line that failed.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t H;
typedef uint32_t U;
API(__declspec(noreturn) void) ExitProcess(U);
API(H) GetStdHandle(U);
API(U) GetFileType(H);
API(int) GetConsoleMode(H, U *);
API(int) ReadFile(H, void *, U, U *, void *);
API(int) WriteFile(H, const void *, U, U *, void *);
API(U) GetLastError(void);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static H output;
static void say(const char *text) {
    U n = 0, done;
    while (text[n]) ++n;
    CHECK(WriteFile(output, text, n, &done, 0) && done == n);
}
static const char *kind(H h) {
    U mode;
    const U type = GetFileType(h);
    const int console = GetConsoleMode(h, &mode);
    CHECK(console ? type == 2 : type == 1 || type == 3);
    return console ? "console" : type == 1 ? "file" : "pipe";
}
void mainCRTStartup(void) {
    char bytes[64];
    U n, done;
    const H input = GetStdHandle((U)-10);
    output = GetStdHandle((U)-11);
    const char *in = kind(input), *out = kind(output);
    say(in), say(" "), say(out), say("\n");
    if (*in == 'c') ExitProcess(0); // nobody types here
    while (ReadFile(input, bytes, sizeof bytes, &n, 0) && n) CHECK(WriteFile(output, bytes, n, &done, 0) && done == n);
    ExitProcess(0);
}
