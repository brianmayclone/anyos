// SPDX-License-Identifier: MIT
// The limit of open files as 32-bit programs see and change it.
static int call(int n, long a, long b, long c) {
    int r;
    __asm__ volatile("int $0x80" : "=a"(r) : "a"(n), "b"(a), "c"(b), "d"(c) : "memory");
    return r;
}
enum { EXIT = 1, WRITE = 4, DUP2 = 63, SETRLIMIT = 75, UGETRLIMIT = 191, NOFILE = 7 };

__attribute__((force_align_arg_pointer, noreturn)) void _start(void) {
    static const char pass[] = "linux_open_limit32: PASS\n";
    static char fail[] = "linux_open_limit32: FAIL step 0\n";
    unsigned first[2] = {0, 0}, set[2], got[2] = {0, 0};
    int step = 0;
#define STEP(x) do { step++; if (!(x)) goto failed; } while (0)
    STEP(call(UGETRLIMIT, NOFILE, (long)first, 0) == 0 && first[0] <= first[1] && first[1] >= 4096);
    set[0] = 2000; set[1] = first[1];
    STEP(call(SETRLIMIT, NOFILE, (long)set, 0) == 0);
    STEP(call(UGETRLIMIT, NOFILE, (long)got, 0) == 0 && got[0] == 2000 && got[1] == first[1]);
    STEP(call(DUP2, 1, 1999, 0) == 1999 && call(DUP2, 1, 2000, 0) == -9);
    set[0] = 10; set[1] = 5;
    STEP(call(SETRLIMIT, NOFILE, (long)set, 0) == -22);
    STEP(call(SETRLIMIT, NOFILE, 16, 0) == -14);
    call(WRITE, 1, (long)pass, sizeof pass - 1);
    call(EXIT, 0, 0, 0);
failed:
    fail[sizeof fail - 3] = (char)('0' + step);
    call(WRITE, 1, (long)fail, sizeof fail - 1);
    call(EXIT, 1, 0, 0);
    __builtin_unreachable();
}
