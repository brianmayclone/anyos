// SPDX-License-Identifier: MIT
// Wait through two descriptors of the same child, without a guest libc.
#ifdef __i386__
enum { WAITID=284, FORK=2, GETPID=20, GETUID=199, POLL=168, PIPE=42,
       READ=3, WRITE=4, CLOSE=6, EXIT=1, SI_PID=3 };
#else
enum { WAITID=247, FORK=57, GETPID=39, GETUID=102, POLL=7, PIPE=22,
       READ=0, WRITE=1, CLOSE=3, EXIT=60, SI_PID=4 };
#endif
enum { PIDFD_OPEN=434, PIDFD_NONBLOCK=0x800, P_PIDFD=3, WEXITED=4, WNOHANG=1,
       WNOWAIT=0x01000000, SIGCHLD=17, CLD_EXITED=1, EBADF=9, ECHILD=10, EAGAIN=11, EINVAL=22 };

static long call(long n, long a, long b, long c, long d, long e) {
#ifdef __i386__
    __asm__ volatile ("int $0x80" : "+a"(n) : "b"(a), "c"(b), "d"(c), "S"(d), "D"(e)
                      : "memory", "cc");
#else
    register long r10 __asm__("r10") = d;
    register long r8 __asm__("r8") = e;
    __asm__ volatile ("syscall" : "+a"(n) : "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8)
                      : "rcx", "r11", "memory", "cc");
#endif
    return n;
}
#define RUN(n,a,b,c,d,e) call(n,(long)(a),(long)(b),(long)(c),(long)(d),(long)(e))
#define CHECK(test) do { if (!(test)) return __LINE__; } while (0)
#define DROP(fd) RUN(CLOSE,fd,0,0,0,0)

// The siginfo union starts at offset 12 on i386, 16 on x86-64.
static int result(long fd, int flags, long expected, long pid) {
    struct { unsigned info[32]; unsigned guard; } out;
    out.guard = 0x12345678;
    for (unsigned i = 0; i < 32; ++i) out.info[i] = ~0u;
    if (RUN(WAITID,P_PIDFD,fd,out.info,WEXITED | flags,0) != expected ||
        out.guard != 0x12345678) return 0;
    if (expected < 0) return 1;
    return out.info[0] == (pid ? SIGCHLD : 0) && !out.info[1] &&
        out.info[2] == (pid ? CLD_EXITED : 0) && out.info[SI_PID] == (unsigned)pid &&
        out.info[SI_PID+1] == (pid ? (unsigned)RUN(GETUID,0,0,0,0,0) : 0) &&
        out.info[SI_PID+2] == (pid ? 37u : 0u);
}

static int probe(void) {
    int gate[2];
    CHECK(!RUN(PIPE,gate,0,0,0,0));
    long pid = RUN(FORK,0,0,0,0,0);
    CHECK(pid >= 0);
    if (!pid) {
        DROP(gate[1]);
        // A broken nonblocking wait must not strand the child forever.
        struct { int fd; short events, revents; } p = {gate[0], 1, 0};
        char byte;
        int ok = RUN(POLL,&p,1,10000,0,0) == 1 &&
            RUN(READ,gate[0],&byte,1,0,0) == 1 && byte == 'x';
        RUN(EXIT,ok ? 37 : 1,0,0,0,0);
        __builtin_unreachable();
    }
    CHECK(!DROP(gate[0]));
    long fd = RUN(PIDFD_OPEN,pid,0,0,0,0);
    long nb = RUN(PIDFD_OPEN,pid,PIDFD_NONBLOCK,0,0,0);
    long self = RUN(PIDFD_OPEN,RUN(GETPID,0,0,0,0,0),0,0,0,0);
    CHECK(fd >= 0 && nb >= 0 && self >= 0);
    CHECK(result(-1, WNOHANG, -EINVAL, 0));
    CHECK(result(gate[1], WNOHANG, -EBADF, 0));
    CHECK(result(self, WNOHANG, -ECHILD, 0));
    CHECK(!DROP(self));
    CHECK(result(self, WNOHANG, -EBADF, 0));
    CHECK(result(fd, WNOHANG, 0, 0));
    CHECK(result(nb, 0, -EAGAIN, 0));
    CHECK(result(nb, WNOHANG, 0, 0));
    CHECK(RUN(WRITE,gate[1],"x",1,0,0) == 1 && !DROP(gate[1]));
    CHECK(result(fd, WNOWAIT, 0, pid));
    CHECK(result(nb, WNOWAIT, 0, pid));
    CHECK(result(fd, 0, 0, pid));
    CHECK(result(fd, WNOHANG, -ECHILD, 0));
    CHECK(result(nb, 0, -ECHILD, 0));
    CHECK(!DROP(nb) && !DROP(fd));
    return 0;
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    int status = probe();
    static const char ok[] = "LXE_PIDWAIT_OK\n";
    if (!status) RUN(WRITE,1,ok,sizeof(ok)-1,0,0);
    RUN(EXIT,status,0,0,0,0);
    __builtin_unreachable();
}
