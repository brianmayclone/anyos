/* 32-bit program to try a debugger on. Needs no C library. */
struct point { int x, y; const char *name; };

static volatile double ratio = 1.5;

static int sys(int number, int a, const void *b, int c)
{
    int result;
    __asm__ volatile("int $0x80" : "=a"(result) : "a"(number), "b"(a), "c"(b), "d"(c) : "memory");
    return result;
}

__attribute__((noinline)) int compute(int a, int b)
{
    struct point p = { a, b, "corner" };
    int sum = 0;
    for (int i = 0; i < 3; i++)
        sum += p.x * i + p.y;
    return sum + (int)(ratio * 2);
}

__attribute__((force_align_arg_pointer)) void _start(void)
{
    int code = compute(1, 10);
    sys(4, 1, "done\n", 5);
    /* Only when the debugger has changed the value. */
    if (code == 100)
        *(volatile int *)16 = 1;
    sys(1, code, 0, 0);
}
