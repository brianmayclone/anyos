// SPDX-License-Identifier: MIT
// Raw syscalls expose the timeout writeback hidden by libc. This executable
// runs unmodified on Linux and on an LXE rootfs without a C library.
#ifdef __i386__
enum { PPOLL=309, PPOLL64=414, POLL=168, SIGMASK=175, PIPE=42, CLOSE=6, READ=3, WRITE=4, EXIT=1 };
#else
enum { PPOLL=271, POLL=7, SIGMASK=14, PIPE=22, CLOSE=3, READ=0, WRITE=1, EXIT=60 };
#endif
enum { IN=1, OUT=4, ERR=8, HUP=16, NVAL=32, EFAULT=14, EINVAL=22, EINTR=4 };
typedef unsigned long long Mask;
typedef struct { int fd; short events, revents; } PollFd;
_Static_assert(sizeof(PollFd) == 8, "Linux pollfd");
union Timeout {
    struct { long sec, ns; unsigned guard; } native;
    struct { long long sec, ns; unsigned guard; } wide;
};
#define CANARY 0x65819a44u
#define RUN(n,a,b,c,d,e) call(n,(long)(a),(long)(b),(long)(c),(long)(d),(long)(e))
#define CHECK(test) do { if (!(test)) return __LINE__; } while (0)
#define SAY(s) RUN(WRITE,1,s,sizeof(s)-1,0,0)

static long call(long n, long a, long b, long c, long d, long e) {
#ifdef __i386__
    __asm__ volatile ("int $0x80" : "+a"(n) : "b"(a), "c"(b), "d"(c), "S"(d), "D"(e)
                      : "memory", "cc");
#else
    register long r10 __asm__("r10") = d;
    register long r8 __asm__("r8") = e;
    // The unused sixth argument on amd64 must not select a 32-bit timeout.
    register long r9 __asm__("r9") = 1;
    __asm__ volatile ("syscall" : "+a"(n) : "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8), "r"(r9)
                      : "rcx", "r11", "memory", "cc");
#endif
    return n;
}

static volatile int signal_seen;
static void handle(int sig) { signal_seen = sig; }
#ifndef __i386__
__attribute__((naked)) static void restore(void) {
    __asm__ volatile("mov $15,%rax; syscall");
}
#endif

static int probe(long nr, int wide) {
    Mask blocked = 1u << 9, empty = 0, old = 0, current = 0;
    CHECK(RUN(SIGMASK,2,&blocked,&old,8,0) == 0);
    int fd[2];
    CHECK(RUN(PIPE,fd,0,0,0,0) == 0);
    // Deliberately misalign the array and cover the larger scratch buffer.
    struct __attribute__((packed, aligned(8))) {
        unsigned char before;
        PollFd entries[20];
        unsigned char after;
    } p = {.before = 0x55, .after = 0xaa};
    for (unsigned i = 0; i < 20; ++i)
        p.entries[i] = (PollFd){-1, IN, 99};
    p.entries[0].fd = fd[0];
    union Timeout t = {0};
    if (wide) {
        t.wide.ns = 3000000;
#ifdef __i386__
        t.wide.ns |= 0x5555555500000000LL; // time64 padding is ignored
#endif
        t.wide.guard = CANARY;
    } else {
        t.native.ns = 3000000;
        t.native.guard = CANARY;
    }
    CHECK(RUN(nr,p.entries,20,&t,&empty,8) == 0);
    CHECK(wide ? (t.wide.ns == 0 && t.wide.guard == CANARY)
               : (t.native.ns == 0 && t.native.guard == CANARY));
    CHECK(p.before == 0x55 && p.after == 0xaa && p.entries[0].fd == fd[0]);
    for (unsigned i = 0; i < 20; ++i)
        CHECK(p.entries[i].revents == 0 && p.entries[i].events == IN);
    CHECK(RUN(SIGMASK,2,0,&current,8,0) == 0 && current == blocked);

    CHECK(RUN(WRITE,fd[1],"a",1,0,0) == 1);
    p.entries[1] = (PollFd){fd[1], OUT, 0};
    p.entries[2] = (PollFd){1000000, 0, 0};
    p.entries[3] = p.entries[0];
    if (wide)
        t.wide.sec = 1LL << 33;
    else
        t.native.sec = 100;
    CHECK(RUN(nr,p.entries,4,&t,&empty,8) == 4);
    CHECK(p.entries[0].revents == IN && p.entries[1].revents == OUT &&
          p.entries[2].revents == NVAL && p.entries[3].revents == IN);
    CHECK(wide ? (t.wide.sec > (1LL << 32) && t.wide.guard == CANARY)
               : (t.native.sec > 0 && t.native.guard == CANARY));
    CHECK(RUN(nr,p.entries,1,0,0,0) == 1);
    CHECK(RUN(CLOSE,fd[1],0,0,0,0) == 0);
    CHECK(RUN(nr,p.entries,1,0,0,0) == 1 && p.entries[0].revents == (IN|HUP));
    char c;
    CHECK(RUN(READ,fd[0],&c,1,0,0) == 1 && c == 'a');
    CHECK(RUN(POLL,p.entries,1,0,0,0) == 1 && p.entries[0].revents == HUP);
    CHECK(RUN(CLOSE,fd[0],0,0,0,0) == 0);
    CHECK(RUN(PIPE,fd,0,0,0,0) == 0);
    CHECK(RUN(CLOSE,fd[0],0,0,0,0) == 0);
    p.entries[0] = (PollFd){fd[1], OUT, 0};
    CHECK(RUN(nr,p.entries,1,0,0,0) == 1 && p.entries[0].revents == (OUT|ERR));
    CHECK(RUN(CLOSE,fd[1],0,0,0,0) == 0);

    t = (union Timeout){0};
    CHECK(RUN(nr,0,0,&t,0,4) == 0); // size is irrelevant without a mask
    CHECK(RUN(nr,0,0,&t,&empty,4) == -EINVAL);
    CHECK(RUN(nr,0,0,&t,-4,8) == -EFAULT);
    CHECK(RUN(nr,0,0,-4,0,0) == -EFAULT);
    CHECK(RUN(nr,-4,1,&t,&empty,8) == -EFAULT);
    CHECK(RUN(nr,0,-1,&t,0,0) == -EINVAL);
    if (wide)
        t.wide.ns = 1000000000;
    else
        t.native.ns = 1000000000;
    CHECK(RUN(nr,0,0,&t,0,0) == -EINVAL);
    t = (union Timeout){.wide.sec = -1};
    CHECK(RUN(nr,0,0,&t,0,0) == -EINVAL);

    // Queue SIGUSR1 while blocked. Only ppoll unmasks it, and sigreturn
    // must reinstate the original mask after running the handler.
    signal_seen = 0;
    struct { void (*fn)(int); long flags; void (*restorer)(void); Mask mask; } action =
#ifdef __i386__
        {handle, 0, 0, 0}; // Request the kernel's legacy sigreturn trampoline.
    enum { ACTION = 174, PID = 20, KILL = 37 };
#else
        {handle, 0x04000000, restore, 0};
    enum { ACTION = 13, PID = 39, KILL = 62 };
#endif
    CHECK(RUN(ACTION,10,&action,0,8,0) == 0);
    long pid = RUN(PID,0,0,0,0,0);
    CHECK(RUN(KILL,pid,10,0,0,0) == 0 && !signal_seen);
    t = (union Timeout){.wide.sec = 2};
    CHECK(RUN(nr,0,0,&t,&empty,8) == -EINTR && signal_seen == 10);
    if (wide)
        CHECK(t.wide.sec >= 0 && t.wide.sec <= 2 && (t.wide.sec || t.wide.ns));
    else
        CHECK(t.native.sec >= 0 && t.native.sec <= 2 && (t.native.sec || t.native.ns));
    CHECK(RUN(SIGMASK,2,&old,&current,8,0) == 0 && current == blocked);
    return 0;
}

void _start(void) {
#ifdef __i386__
    int result = probe(PPOLL, 0);
    if (!result)
        result = probe(PPOLL64, 1);
    if (!result)
        SAY("LXE_PPOLL_I386_OK\n");
#else
    int result = probe(PPOLL, 1);
    if (!result)
        SAY("LXE_PPOLL_AMD64_OK\n");
#endif
    RUN(EXIT,result,0,0,0,0);
    __builtin_unreachable();
}
