// Freestanding Android x86-64 ABI check, independent of Bionic.
#ifndef __ANDROID__
#error Compile this fixture for Android
#endif
static long call(long n, long a, long b, long c) {
    __asm__ volatile ("syscall" : "+a"(n) : "D"(a), "S"(b), "d"(c) : "rcx","r11","memory");
    return n;
}
static int equal(const char *p, const char *q) {
    while (*p && *p == *q) { ++p; ++q; }
    return *p == *q;
}
__asm__(".global _start\n_start:\nmov %rsp,%rdi\ncall check\nud2");
__attribute__((noreturn)) void check(long *stack) {
    long argc = *stack;
    char **argv = (char **)(stack + 1);
    int ok = argc == 1 && equal(argv[0], "/system/bin/bootstrap");
    int root = 0, data = 0;
    for (char **env = argv + argc + 1; *env; ++env) {
        root |= equal(*env, "ANDROID_ROOT=/system");
        data |= equal(*env, "ANDROID_DATA=/data");
        if (equal(*env, "LXE=1")) ok = 0;
    }
    long ts[2];
    ok &= root && data && call(228, 1, (long)ts, 0) == 0;
    ok &= call(39, 0, 0, 0) > 0;
    // Runtime members are read-only and limited to a single path component.
    ok &= call(257, -100, (long)"/system/bin/bootstrap", 1) == -13;
    ok &= call(257, -100, (long)"/system/bin/../bin/bootstrap", 0) == -2;
    ok &= call(257, -100, (long)"/proc/self/exe", 0) == -2;
    ok &= call(10, 0, 4096, 7) == -38; // executable mprotect is unavailable
    static const char message[] = "AXE_BOOTSTRAP_OK\n";
    if (ok) ok = call(1, 1, (long)message, sizeof(message)-1) == sizeof(message)-1;
    call(231, ok ? 0 : 31, 0, 0);
    __builtin_unreachable();
}
