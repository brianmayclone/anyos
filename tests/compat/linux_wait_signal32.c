/* The i386 side of linux_wait_signal.c. It needs no 32-bit libc:
 *   cc -m32 -O2 -static -nostdlib -ffreestanding -fno-pie -no-pie -fno-stack-protector
 * Exits with 32 if waitpid returns EINTR and restarts with SA_RESTART, and
 * alarm, setitimer, getitimer, pause, timer_create, real-time signals and the
 * old signal, sigaction and sigprocmask work.
 */
static volatile int caught, sleeper, fourth = 8;

static int call(int nr, int a, const void *b, const void *c) {
    int result;
    __asm__ volatile("int $0x80" : "=a"(result) : "a"(nr), "b"(a), "c"(b), "d"(c), "S"(fourth) : "memory");
    return result;
}

static void note(int sig) {
    (void)sig;
    caught++;
    /* The child ends only now, however long the host stood still before. */
    if (sleeper) call(37, sleeper, (void *)9, 0);
}

static int round_trip(unsigned long flags) {
    struct { void (*handler)(int); unsigned long flags; void *restorer; unsigned long mask[2]; } sa =
        {note, flags, 0, {0, 0}};
    int soon[2] = {0, 100000000}, rest[2] = {20, 0};
    caught = 0;
    call(174, 14, &sa, 0);                  /* rt_sigaction(SIGALRM) */
    int pid = call(2, 0, 0, 0);             /* fork */
    if (pid == 0) {
        call(162, (int)rest, 0, 0);         /* nanosleep */
        call(1, 0, 0, 0);
    }
    sleeper = pid;
    int sender = call(2, 0, 0, 0);
    if (sender == 0) {
        call(162, (int)soon, 0, 0);
        call(37, call(64, 0, 0, 0), (void *)14, 0); /* kill(getppid(), SIGALRM) */
        call(1, 0, 0, 0);
    }
    int first = call(7, pid, 0, 0);         /* waitpid */
    int ok = flags ? first == pid : first == -4 && call(7, pid, 0, 0) == pid;
    sleeper = 0;
    return ok && caught == 1 && call(7, sender, 0, 0) == sender;
}

static volatile int record[6];
static void details(int sig, const int *info) {
    (void)sig;
    for (int i = 0; i < 6; i++) record[i] = info[i];
    caught++;
}

static int posix_timer(void) {
    struct { void (*handler)(int, const int *); unsigned long flags; void *restorer; unsigned long mask[2]; } sa =
        {details, 4, 0, {0, 0}};                    /* SA_SIGINFO */
    int event[16] = {0x12345678, 14, 0}, id = -1;   /* sigval, SIGALRM, SIGEV_SIGNAL */
    int once[4] = {0, 0, 0, 50000000}, left[4] = {1, 1, 1, 1};
    long long once64[4] = {0, 0, 0, 50000000};
    caught = 0;
    int ok = call(174, 14, &sa, 0) == 0 && call(259, 1, event, &id) == 0 && id >= 0;
    fourth = 0;                                     /* no old value */
    ok = ok && call(260, id, 0, once) == 0          /* timer_settime */
        && call(29, 0, 0, 0) == -4 && caught == 1
        && record[0] == 14 && record[2] == -2 && record[3] == id && record[4] == 0 && record[5] == 0x12345678
        && call(261, id, left, 0) == 0 && !(left[0] | left[1] | left[2] | left[3])
        && call(409, id, 0, once64) == 0            /* timer_settime64 */
        && call(29, 0, 0, 0) == -4 && caught == 2
        && call(262, id, 0, 0) == 0 && call(263, id, 0, 0) == 0 && call(263, id, 0, 0) == -22;
    fourth = 8;
    return ok;
}

/* The oldest signal call resets the handler when it runs. */
static int old_signal(void) {
    caught = 0;
    return call(48, 14, note, 0) != -22 && call(48, 14, note, 0) == (int)note
        && call(37, call(20, 0, 0, 0), (void *)14, 0) == 0 && caught == 1
        && call(48, 14, 0, 0) == 0 && call(48, 9, note, 0) == -22;
}

/* Real-time signals 40 and 64: queued, with a value, and part of every mask. */
static int real_time(void) {
    struct { void (*handler)(int, const int *); unsigned long flags; void *restorer; unsigned long mask[2]; } sa =
        {details, 4, 0, {0, 0}};
    unsigned both[2] = {0, 1u << 7 | 1u << 31}, only_40[2] = {0, 1u << 7}, got[2] = {0, 0};
    unsigned word = 1u << 9, before = 0;
    int info[32] = {0, 0, -1}, me = call(20, 0, 0, 0);              /* SI_QUEUE */
    caught = 0;
    int ok = call(174, 40, &sa, 0) == 0 && call(174, 64, &sa, 0) == 0
        && call(175, 0, both, 0) == 0                               /* SIG_BLOCK */
        && call(126, 2, &word, &before) == 0 && before == 0         /* the old call leaves them alone */
        && call(175, 0, 0, got) == 0 && got[0] == word && got[1] == both[1];
    for (int i = 0; i < 3; i++) {
        info[3] = me;                                               /* as sigqueue does */
        info[5] = 0x11223340 + i;
        ok = ok && call(178, me, (void *)40, info) == 0;            /* rt_sigqueueinfo */
    }
    ok = ok && call(238, me, (void *)64, 0) == 0 && caught == 0     /* tkill */
        && call(177, (int)only_40, info, 0) == 40 && info[0] == 40 && info[2] == -1 && info[5] == 0x11223340
        && call(175, 1, only_40, 0) == 0 && caught == 2             /* SIG_UNBLOCK */
        && record[0] == 40 && record[2] == -1 && record[3] == me && record[5] == 0x11223342
        && call(175, 0, 0, got) == 0 && got[0] == word && got[1] == 1u << 31 /* restored after the handler */
        && call(126, 2, &before, 0) == 0 && caught == 2
        && call(175, 2, &(unsigned[2]){0, 0}, 0) == 0 && caught == 3 && record[0] == 64 && record[2] == -6;
    /* The frame of a handler without SA_SIGINFO keeps the upper half too. */
    struct { void (*handler)(int); unsigned long flags; void *restorer; unsigned long mask[2]; } plain =
        {note, 0, 0, {0, 0}};
    return ok && call(174, 14, &plain, 0) == 0 && call(175, 2, both, 0) == 0
        && call(37, me, (void *)14, 0) == 0 && caught == 4
        && call(175, 2, &(unsigned[2]){0, 0}, got) == 0 && got[0] == 0 && got[1] == both[1];
}

static int timers(void) {
    struct { void (*handler)(int); unsigned long mask, flags; void *restorer; } old = {note, 0, 0, 0}, got = {0, 0, 0, 0};
    int once[4] = {0, 0, 0, 50000}, left[4] = {1, 1, 1, 1};
    caught = 0;
    return call(67, 14, &old, 0) == 0       /* sigaction(SIGALRM) */
        && call(67, 14, 0, &got) == 0 && got.handler == note
        && call(104, 0, once, 0) == 0       /* setitimer(ITIMER_REAL) */
        && call(29, 0, 0, 0) == -4 && caught == 1 /* pause */
        && call(105, 0, left, 0) == 0 && !(left[0] | left[1] | left[2] | left[3])
        && call(27, 5, 0, 0) == 0 && call(27, 0, 0, 0) == 5; /* alarm */
}

__attribute__((force_align_arg_pointer, noreturn)) void _start(void) {
    int ok = round_trip(0) && round_trip(0x10000000) && timers() && posix_timer() && old_signal() && real_time();
    for (;;) call(1, ok ? 32 : 1, 0, 0);
}
