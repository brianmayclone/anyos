/* Freestanding Linux signalfd reference and LXE regression probe. */
#ifdef __i386__
enum { EXIT=1, FORK=2, READ=3, WRITE=4, CLOSE=6, WAIT=7, PID=20, KILL=37, DUP=41,
       FCNTL=55, POLL=168, SIGMASK=175, PENDING=176, TIMEDWAIT=177, UID=199, EP_CTL=255,
       EP_WAIT=256, TGKILL=270, SIGNALFD=321, SIGNALFD4=327, EP_CREATE=329 };
#else
enum { EXIT=60, FORK=57, READ=0, WRITE=1, OPEN=2, CLOSE=3, WAIT=61, PID=39, KILL=62,
       DUP=32, FCNTL=72, POLL=7, SIGMASK=14, PENDING=127, TIMEDWAIT=128, UID=102, EP_CTL=233,
       EP_WAIT=232, TGKILL=234, SIGNALFD=282, SIGNALFD4=289, EP_CREATE=291,
       CLONE=56, CHROOT=161 };
#endif

static long call(long nr, long a, long b, long c, long d, long e) {
#ifdef __i386__
    __asm__ volatile ("int $0x80" : "+a"(nr) : "b"(a), "c"(b), "d"(c), "S"(d), "D"(e)
                      : "memory", "cc");
#else
    register long r10 __asm__("r10") = d;
    register long r8 __asm__("r8") = e;
    __asm__ volatile ("syscall" : "+a"(nr) : "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8)
                      : "rcx", "r11", "memory", "cc");
#endif
    return nr;
}

#define RUN(n,a,b,c,d) call(n,(long)(a),(long)(b),(long)(c),(long)(d),0)
#define STR(x) #x
#define LINE(x) STR(x)
#define SAY(s) RUN(WRITE,1,s,sizeof(s)-1,0)
#define CHECK(cond) do { if (!(cond)) { SAY("SIGNALFD_FAIL " LINE(__LINE__) "\n"); return __LINE__; } } while (0)
#define ID(n) RUN(n,0,0,0,0)

typedef unsigned long long mask_t;
#define BIT(sig) (1ULL << ((sig)-1))
enum { USR1=10, USR2=12, CHLD=17, NONBLOCK=0x800, CLOEXEC=0x80000 };
struct pollfd { int fd; short events, revents; };
struct event { unsigned events, data[2]; };
struct info {
    unsigned signo;
    int err, code;
    int pid;
    unsigned uid, unused[5], status, rest[21];
};
_Static_assert(sizeof(struct info) == 128, "Linux signalfd ABI");

static volatile int deliveries, codes[2];

static void handle(int sig, int *info, void *ctx) {
    (void)ctx;
    int i = deliveries;
    if (i < 2) codes[i] = sig == USR1 ? info[2] : 99;
    deliveries = i + 1;
}

__attribute__((naked)) static void restore(void) {
#ifdef __i386__
    __asm__ volatile ("mov $173,%eax; int $0x80");
#else
    __asm__ volatile ("mov $15,%eax; syscall");
#endif
}

static int probe(void) {
    long me = ID(PID);
    unsigned uid = ID(UID);
    mask_t mask = BIT(USR1) | BIT(USR2) | BIT(CHLD), one = BIT(USR1), pending = 0;
    struct info s[2];
    CHECK(RUN(SIGMASK,0,&mask,0,8) == 0);
    CHECK(RUN(SIGNALFD4,-1,&mask,4,0) == -22);
    CHECK(RUN(SIGNALFD4,-1,&mask,8,1) == -22);
    CHECK(RUN(SIGNALFD,-1,0,8,0) == -14);
    CHECK(RUN(SIGNALFD,-2,&mask,8,0) == -9);
    CHECK(RUN(SIGNALFD,1,&mask,8,0) == -22);
    long fd = RUN(SIGNALFD4,-1,&one,8,NONBLOCK|CLOEXEC);
    CHECK(fd >= 0);
    CHECK(RUN(FCNTL,fd,1,0,0) == 1 && RUN(FCNTL,fd,3,0,0) == (NONBLOCK|2));
    CHECK(RUN(READ,fd,s,127,0) == -22);
    CHECK(RUN(READ,fd,s,sizeof(s),0) == -11);
    CHECK(RUN(WRITE,fd,s,128,0) == -22);
    long dup = RUN(DUP,fd,0,0,0);
    CHECK(dup >= 0);
    CHECK(RUN(FCNTL,dup,1,0,0) == 0 && RUN(FCNTL,dup,3,0,0) == (NONBLOCK|2));
    CHECK(RUN(FCNTL,dup,4,0,0) == 0 && RUN(FCNTL,fd,3,0,0) == 2);
    CHECK(RUN(FCNTL,fd,4,NONBLOCK,0) == 0 && RUN(FCNTL,dup,3,0,0) == (NONBLOCK|2));

    struct pollfd p = {fd, 5, 0};
    CHECK(RUN(KILL,me,USR2,0,0) == 0);
    CHECK(RUN(POLL,&p,1,0,0) == 0 && p.revents == 0);
    CHECK(RUN(READ,fd,s,sizeof(s),0) == -11);
    CHECK(RUN(SIGNALFD,dup,&mask,8,0) == dup);
    CHECK(RUN(FCNTL,dup,3,0,0) == (NONBLOCK|2));
    CHECK(RUN(POLL,&p,1,0,0) == 1 && p.revents == 1);
    CHECK(RUN(KILL,me,USR1,0,0) == 0);
    CHECK(RUN(KILL,me,USR1,0,0) == 0);
    CHECK(RUN(PENDING,&pending,8,0,0) == 0 && pending == (BIT(USR1)|BIT(USR2)));
    CHECK(RUN(READ,fd,s,sizeof(s),0) == 256);
    CHECK(s[0].signo == USR1 && s[0].code == 0 && s[0].pid == me && s[0].uid == uid);
    CHECK(s[1].signo == USR2 && s[1].code == 0 && s[1].pid == me && s[1].uid == uid);
    CHECK(s[0].status == 0 && s[0].err == 0 && s[1].status == 0);
    CHECK(RUN(PENDING,&pending,8,0,0) == 0 && pending == 0);
    CHECK(RUN(READ,dup,s,sizeof(s),0) == -11);

    CHECK(RUN(TGKILL,me,me,USR1,0) == 0);
    CHECK(RUN(READ,fd,s,128,0) == 128 && s[0].signo == USR1);
    CHECK(s[0].code == -6 && s[0].pid == me && s[0].uid == uid);

    /* kill and tgkill coalesce separately. The thread queue wins even
       when the process signal arrived first or has a lower number. */
    for (int first = 0; first < 2; ++first) {
        if (first) CHECK(RUN(TGKILL,me,me,USR1,0) == 0);
        CHECK(RUN(KILL,me,USR1,0,0) == 0);
        CHECK(RUN(KILL,me,USR1,0,0) == 0);
        CHECK(RUN(TGKILL,me,me,USR1,0) == 0);
        CHECK(RUN(TGKILL,me,me,USR1,0) == 0);
        CHECK(RUN(READ,fd,s,128,0) == 128 && s[0].code == -6);
        CHECK(RUN(PENDING,&pending,8,0,0) == 0 && pending == BIT(USR1));
        CHECK(RUN(READ,dup,s,sizeof(s),0) == 128 && s[0].code == 0);
        CHECK(RUN(PENDING,&pending,8,0,0) == 0 && !pending);
        CHECK(RUN(READ,fd,s,128,0) == -11);
    }
    CHECK(RUN(KILL,me,USR1,0,0) == 0);
    CHECK(RUN(TGKILL,me,me,USR2,0) == 0);
    CHECK(RUN(READ,fd,s,sizeof(s),0) == 256);
    CHECK(s[0].signo == USR2 && s[0].code == -6);
    CHECK(s[1].signo == USR1 && s[1].code == 0);

    long ep = ID(EP_CREATE);
    CHECK(ep >= 0 && RUN(SIGNALFD4,ep,&mask,8,0) == -22);
    struct event watch = {0x80000001u,{123,456}}, out;
    CHECK(RUN(EP_CTL,ep,1,fd,&watch) == 0);
    CHECK(RUN(EP_WAIT,ep,&out,1,0) == 0);
    for (int i=0; i<3; i++) {
        CHECK(RUN(KILL,me,USR1,0,0) == 0);
        CHECK(RUN(EP_WAIT,ep,&out,1,100) == 1);
        CHECK(out.events == 1 && out.data[0] == 123 && out.data[1] == 456);
        CHECK(RUN(EP_WAIT,ep,&out,1,0) == 0);
        CHECK(RUN(READ,dup,s,255,0) == 128 && s[0].signo == USR1);
    }
    watch.events = 0x40000001u;
    CHECK(RUN(EP_CTL,ep,3,fd,&watch) == 0);
    CHECK(RUN(KILL,me,USR1,0,0) == 0);
    CHECK(RUN(EP_WAIT,ep,&out,1,100) == 1);
    CHECK(RUN(EP_WAIT,ep,&out,1,0) == 0);
    CHECK(RUN(EP_CTL,ep,3,fd,&watch) == 0);
    CHECK(RUN(EP_WAIT,ep,&out,1,100) == 1);
    CHECK(RUN(CLOSE,ep,0,0,0) == 0);
    CHECK(RUN(CLOSE,dup,0,0,0) == 0);

    /* A shared signalfd reads only the caller's signals. The parent still
     * has a pending USR1 when its child receives a clean signal queue. */
    long child = ID(FORK);
    CHECK(child >= 0);
    if (!child) {
        CHECK(RUN(READ,fd,s,128,0) == -11);
        CHECK(RUN(KILL,ID(PID),USR2,0,0) == 0);
        CHECK(RUN(READ,fd,s,128,0) == 128 && s[0].pid == ID(PID));
        return 37;
    }
    CHECK(RUN(READ,fd,s,128,0) == 128 && s[0].signo == USR1);
    CHECK(RUN(POLL,&p,1,2000,0) == 1 && p.revents == 1);
    CHECK(RUN(READ,fd,s,sizeof(s),0) == 128);
    CHECK(s[0].signo == CHLD && s[0].code == 1 && s[0].status == 37);
    CHECK(s[0].pid == child && s[0].uid == uid);
    int status;
    CHECK(RUN(WAIT,child,&status,0,0) == child && status == (37<<8));
    CHECK(RUN(READ,fd,s,sizeof(s),0) == -11);
    CHECK(RUN(CLOSE,fd,0,0,0) == 0);

    /* Legacy blocking signalfd returns as soon as one record is available. */
    fd = RUN(SIGNALFD,-1,&mask,8,0);
    CHECK(fd >= 0 && RUN(FCNTL,fd,3,0,0) == 2);
    child = ID(FORK);
    CHECK(child >= 0);
    if (!child) return 42;
    CHECK(RUN(READ,fd,s,sizeof(s),0) == 128);
    CHECK(s[0].signo == CHLD && s[0].pid == child && s[0].status == 42);
    CHECK(RUN(WAIT,child,&status,0,0) == child && status == (42<<8));
    CHECK(RUN(CLOSE,fd,0,0,0) == 0);
    /* The synchronous wait shares pending signals with signalfd but has
       a different siginfo layout. Verify both Linux timespec ABIs too. */
    long zero[2]={0,0}, invalid[2]={0,1000000000}, delay[2]={0,2000000};
    unsigned info[32];
    unsigned base = sizeof(long)==4 ? 3 : 4;
    CHECK(RUN(TIMEDWAIT,&one,0,zero,4)==-22);
    CHECK(RUN(TIMEDWAIT,0,0,zero,8)==-14);
    CHECK(RUN(TIMEDWAIT,&one,0,invalid,8)==-22);
    CHECK(RUN(TIMEDWAIT,&one,0,delay,8)==-11);
    CHECK(RUN(KILL,me,USR2,0,0)==0);
    CHECK(RUN(TIMEDWAIT,&one,info,zero,8)==-11);
    CHECK(RUN(KILL,me,USR1,0,0)==0);
    CHECK(RUN(TIMEDWAIT,&one,info,zero,8)==USR1);
    CHECK(info[0]==USR1 && !info[1] && !info[2] && info[base]==(unsigned)me && info[base+1]==uid);
    CHECK(RUN(PENDING,&pending,8,0,0)==0 && pending==BIT(USR2));
    CHECK(RUN(TIMEDWAIT,&mask,0,0,8)==USR2);
    CHECK(RUN(TIMEDWAIT,&mask,0,zero,8)==-11);
#ifdef __i386__
    long long t64[2]={0,0};
    CHECK(RUN(421,&mask,0,t64,8)==-11);
#endif
    child=ID(FORK);
    CHECK(child>=0);
    if (!child) return 37;
    long deadline[2]={2,0};
    CHECK(RUN(TIMEDWAIT,&mask,info,deadline,8)==CHLD);
    CHECK(info[0]==CHLD && info[2]==1 && info[base]==(unsigned)child && info[base+2]==37);
    CHECK(RUN(WAIT,child,&status,0,0)==child && status==(37<<8));
    SAY("SIGTIMEDWAIT_OK\n");
    /* The second payload must survive construction and return of the
       first handler frame, including on i386. */
    struct { long fn, flags, restorer; mask_t blocked; } action =
        {(long)handle, 0x04000004, (long)restore, 0};
#ifdef __i386__
    CHECK(RUN(174,USR1,&action,0,8) == 0);
#else
    CHECK(RUN(13,USR1,&action,0,8) == 0);
#endif
    CHECK(RUN(KILL,me,USR1,0,0) == 0);
    CHECK(RUN(TGKILL,me,me,USR1,0) == 0);
    CHECK(RUN(SIGMASK,1,&one,0,8) == 0);
    ID(PID);
    CHECK(deliveries == 2 && codes[0] == -6 && codes[1] == 0);
    SAY("SIGNALFD_OK\n");
    return 0;
}

#ifdef LXE_NAMESPACE
/* Guest only. Match the launcher's unprivileged user, PID and mount scopes. */
static int namespaced(void) {
    CHECK(ID(UID) == 1000);
    long pid = RUN(CLONE,0x30020000|CHLD,0,0,0);
    CHECK(pid >= 0);
    if (pid) {
        int status;
        CHECK(RUN(WAIT,pid,&status,0,0) == pid && status == 0);
        SAY("SIGNALFD_NAMESPACE_OK\n");
        return 0;
    }
    CHECK(ID(PID) == 1 && ID(UID) == 65534);
    long map = RUN(OPEN,"/proc/self/uid_map",1,0,0);
    CHECK(map >= 0 && RUN(WRITE,map,"1000 1000 1\n",12,0) == 12);
    CHECK(RUN(CLOSE,map,0,0,0) == 0 && ID(UID) == 1000);
    CHECK(RUN(CHROOT,"/proc/self/fdinfo/",0,0,0) == 0);
    CHECK(RUN(OPEN,"/dev/urandom",0,0,0) == -2);
    return probe();
}
#endif

void _start(void) {
#ifdef LXE_NAMESPACE
    int code = namespaced();
#else
    int code = probe();
#endif
    RUN(EXIT,code,0,0,0);
    __builtin_unreachable();
}
