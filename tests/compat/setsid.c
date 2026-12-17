/* Freestanding so the same session and process-group contract is checked
 * with the i386 INT 0x80 and x86-64 SYSCALL entry paths. */
#ifdef __i386__
#define SELF "/opt/session32"
enum { EXIT=1, FORK=2, READ=3, WRITE=4, OPEN=5, CLOSE=6, WAIT=7, EXEC=11, PID=20, PIPE=42,
       IOCTL=54, FCNTL=55, SETPGID=57, DUP2=63, PPID=64, GETPGRP=65, SETSID=66, GETPGID=132, GETSID=147 };
#else
#define SELF "/opt/session64"
enum { EXIT=60, FORK=57, READ=0, WRITE=1, OPEN=2, CLOSE=3, WAIT=61, EXEC=59, PID=39, PIPE=22,
       IOCTL=16, FCNTL=72, SETPGID=109, DUP2=33, PPID=110, GETPGRP=111, SETSID=112, GETPGID=121, GETSID=124 };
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
#define CHECK(cond) do { if (!(cond)) { SAY("SESSION_FAIL " LINE(__LINE__) "\n"); return __LINE__; } } while (0)
#define ID(n) RUN(n,0,0,0,0)

enum { TTY=9, READY=10, GO=11 };
static int probe(void) {
    long me = ID(PID), pg = ID(GETPGRP), sid = ID(GETSID);
    CHECK(me > 0 && pg > 0 && sid > 0);
    CHECK(RUN(GETSID,me,0,0,0) == sid);
    CHECK(RUN(GETPGID,me,0,0,0) == pg && ID(GETPGID) == pg);
    char c;
    int status, gate[2], ready[2];
    if (RUN(FCNTL,TTY,1,0,0) == 0) {
        /* Grandchild after exec. The inherited terminal FD still works. */
        CHECK(sid == ID(PPID) && pg == sid);
        CHECK(RUN(OPEN,"/dev/tty",2,0,0) == -6);
        unsigned short size[4];
        CHECK(RUN(IOCTL,TTY,0x5413,size,0) == 0);
        CHECK(RUN(IOCTL,TTY,0x540f,&status,0) == -25);
        CHECK(RUN(WRITE,READY,"!",1,0) == 1);
        CHECK(RUN(READ,GO,&c,1,0) == 1);
        CHECK(ID(SETSID) == me && ID(GETSID) == me);
        return 0;
    }
    CHECK(RUN(GETSID,-1,0,0,0) == -3);
    CHECK(RUN(GETPGID,0x7fffffff,0,0,0) == -3);
    CHECK(RUN(SETPGID,0,-1,0,0) == -22);
    CHECK(RUN(SETPGID,0x7fffffff,0,0,0) == -3);
    long tty = RUN(OPEN,"/dev/tty",2,0,0);
    CHECK(tty >= 0);
    long child = ID(FORK);
    CHECK(child >= 0);
    if (!child) {
        long self = ID(PID);
        CHECK(ID(PPID) == me && ID(GETPGRP) == pg && ID(GETSID) == sid);
        CHECK(RUN(SETPGID,me,0,0,0) == -3);
        CHECK(ID(SETSID) == self && ID(GETSID) == self && ID(GETPGRP) == self);
        CHECK(ID(SETSID) == -1 && ID(SETPGID) == -1);
        CHECK(RUN(GETSID,me,0,0,0) == sid && RUN(GETPGID,me,0,0,0) == pg);
        CHECK(RUN(OPEN,"/dev/tty",2,0,0) == -6);
        CHECK(RUN(PIPE,gate,0,0,0) == 0 && RUN(PIPE,ready,0,0,0) == 0);
        long sub = ID(FORK);
        CHECK(sub >= 0);
        if (!sub) {
            CHECK(RUN(DUP2,tty,TTY,0,0) == TTY);
            CHECK(RUN(DUP2,ready[1],READY,0,0) == READY);
            CHECK(RUN(DUP2,gate[0],GO,0,0) == GO);
            char *argv[] = {SELF, 0};
            RUN(EXEC,SELF,argv,0,0);
            CHECK(0);
        }
        CHECK(RUN(CLOSE,ready[1],0,0,0) == 0);
        CHECK(RUN(READ,ready[0],&c,1,0) == 1);
        CHECK(RUN(SETPGID,sub,0,0,0) == -13);
        CHECK(RUN(WRITE,gate[1],"!",1,0) == 1);
        CHECK(RUN(WAIT,sub,&status,0,0) == sub && status == 0);
        return 0;
    }
    CHECK(RUN(WAIT,child,&status,0,0) == child && status == 0);
    CHECK(ID(GETSID) == sid && ID(GETPGRP) == pg);

    /* A parent may place a child into its own group before exec. A group
     * leader must leave its group before creating a session. */
    CHECK(RUN(PIPE,gate,0,0,0) == 0);
    child = ID(FORK);
    CHECK(child >= 0);
    if (!child) {
        CHECK(RUN(READ,gate[0],&c,1,0) == 1);
        CHECK(ID(GETSID) == sid && ID(GETPGRP) == ID(PID));
        CHECK(ID(SETSID) == -1);
        CHECK(RUN(SETPGID,0,pg,0,0) == 0 && ID(GETPGRP) == pg);
        CHECK(ID(SETSID) == ID(PID));
        return 0;
    }
    CHECK(RUN(SETPGID,child,0,0,0) == 0);
    CHECK(RUN(GETPGID,child,0,0,0) == child);
    CHECK(RUN(GETSID,child,0,0,0) == sid);
    CHECK(RUN(WRITE,gate[1],"!",1,0) == 1);
    CHECK(RUN(WAIT,child,&status,0,0) == child && status == 0);
    CHECK(ID(GETSID) == sid && ID(GETPGRP) == pg);
    SAY("SESSION_OK\n");
    return 0;
}

void _start(void) {
    RUN(EXIT,probe(),0,0,0);
    __builtin_unreachable();
}
