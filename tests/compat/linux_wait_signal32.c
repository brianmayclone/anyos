/* The i386 side of linux_wait_signal.c. It needs no 32-bit libc:
 *   cc -m32 -O2 -static -nostdlib -ffreestanding -fno-pie -no-pie -fno-stack-protector
 * Exits with 32 if waitpid returns EINTR and restarts with SA_RESTART.
 */
static volatile int caught;

static int call(int nr, int a, const void *b, const void *c) {
    int result;
    /* The fourth argument is only read by rt_sigaction. */
    __asm__ volatile("int $0x80" : "=a"(result) : "a"(nr), "b"(a), "c"(b), "d"(c), "S"(8) : "memory");
    return result;
}

static void note(int sig) { (void)sig; caught++; }

static int round_trip(unsigned long flags) {
    struct { void (*handler)(int); unsigned long flags; void *restorer; unsigned long mask[2]; } sa =
        {note, flags, 0, {0, 0}};
    int soon[2] = {0, 100000000}, rest[2] = {0, 400000000};
    caught = 0;
    call(174, 14, &sa, 0);                  /* rt_sigaction(SIGALRM) */
    int pid = call(2, 0, 0, 0);             /* fork */
    if (pid == 0) {
        call(162, (int)rest, 0, 0);         /* nanosleep */
        call(1, 0, 0, 0);
    }
    int sender = call(2, 0, 0, 0);
    if (sender == 0) {
        call(162, (int)soon, 0, 0);
        call(37, call(64, 0, 0, 0), (void *)14, 0); /* kill(getppid(), SIGALRM) */
        call(1, 0, 0, 0);
    }
    int first = call(7, pid, 0, 0);         /* waitpid */
    int ok = flags ? first == pid : first == -4 && call(7, pid, 0, 0) == pid;
    return ok && caught == 1 && call(7, sender, 0, 0) == sender;
}

__attribute__((force_align_arg_pointer, noreturn)) void _start(void) {
    int ok = round_trip(0) && round_trip(0x10000000);
    for (;;) call(1, ok ? 32 : 1, 0, 0);
}
