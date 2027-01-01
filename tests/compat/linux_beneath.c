// SPDX-License-Identifier: MIT
// Open directories one component at a time, as GNU tar does. The same
// open_how and the same checks run without libc on x86-64 and i386.
#ifdef __i386__
enum { RENAMEAT=302, OPENAT=295, MKDIRAT=296, UNLINKAT=301, SYMLINKAT=304, FCNTL=55,
       GETPID=20, CLOSE=6, WRITE=4, EXIT=1 };
#else
enum { RENAMEAT=264, OPENAT=257, MKDIRAT=258, UNLINKAT=263, SYMLINKAT=266, FCNTL=72,
       GETPID=39, CLOSE=3, WRITE=1, EXIT=60 };
#endif
enum { OPENAT2=437, FDCWD=-100, REMOVEDIR=0x200, GETFD=1, GETFL=3, BENEATH=8,
       DIRECTORY=00200000, NOFOLLOW=00400000, CLOEXEC=02000000, PATH=010000000 };
static const struct { unsigned long long flags, mode, resolve; } how = {
    PATH | CLOEXEC | DIRECTORY | NOFOLLOW, 0, BENEATH
};
_Static_assert(sizeof(how) == 24, "Linux open_how");

static long call(long n, long a, long b, long c, long d) {
#ifdef __i386__
    __asm__ volatile ("int $0x80" : "+a"(n) : "b"(a), "c"(b), "d"(c), "S"(d)
                      : "memory", "cc");
#else
    register long r10 __asm__("r10") = d;
    __asm__ volatile ("syscall" : "+a"(n) : "D"(a), "S"(b), "d"(c), "r"(r10)
                      : "rcx", "r11", "memory", "cc");
#endif
    return n;
}
#define RUN(n,a,b,c,d) call(n,(long)(a),(long)(b),(long)(c),(long)(d))
#define CHECK(test) do { if (!(test)) { result = __LINE__; goto cleanup; } } while (0)
#define CLEAN(op) do { if ((op) != 0 && !result) result = __LINE__; } while (0)
#define STEP(fd,name) RUN(OPENAT2,fd,name,&how,sizeof(how))
#define CLOSE_FD(fd) do { if ((fd) >= 0) CLEAN(RUN(CLOSE,fd,0,0,0)); } while (0)

static int flags(long fd) {
    return fd >= 0 && RUN(FCNTL,fd,GETFD,0,0) == 1
        && RUN(FCNTL,fd,GETFL,0,0) == (PATH | DIRECTORY | NOFOLLOW);
}

static int probe(void) {
    static char name[] = "/var/tmp/lxe-beneath-0000000000";
    unsigned pid = RUN(GETPID,0,0,0,0);
    for (unsigned i = sizeof(name)-2; pid; --i, pid /= 10)
        name[i] = '0' + pid % 10;
    int result = 0, made_outer = 0, made_inner = 0, made_link = 0, made_leaf = 0;
    int moved = 0, replacement = 0;
    long base = -1, outer = -1, inner = -1, other = -1;
    if (RUN(MKDIRAT,FDCWD,name,0700,0)) return __LINE__;
    base = RUN(OPENAT,FDCWD,name,DIRECTORY | NOFOLLOW,0);
    CHECK(base >= 0);
    CHECK(RUN(MKDIRAT,base,"outer",0700,0) == 0);
    made_outer = 1;
    outer = STEP(base,"outer/");
    CHECK(flags(outer));
    CHECK(RUN(MKDIRAT,outer,"inner",0700,0) == 0);
    made_inner = 1;
    inner = STEP(outer,"inner/");
    CHECK(flags(inner));
    // The returned handle must point at inner, not at either ancestor.
    CHECK(RUN(MKDIRAT,inner,"leaf",0700,0) == 0);
    made_leaf = 1;
    long leaf = RUN(OPENAT,base,"outer/inner/leaf",DIRECTORY | NOFOLLOW,0);
    CHECK(leaf >= 0);
    CLOSE_FD(leaf);
    other = RUN(OPENAT,FDCWD,name,PATH | DIRECTORY | NOFOLLOW,0);
    CHECK(other >= 0);
    long again = STEP(other,"outer/");
    int valid = flags(again);
    CLOSE_FD(again);
    CHECK(valid);

    // All escape targets exist. A trailing slash can force link traversal
    // even with O_NOFOLLOW. Rejecting an unsupported walk is acceptable.
    CHECK(RUN(SYMLINKAT,"..",outer,"up",0) == 0);
    made_link = 1;
    CHECK(STEP(outer,"up/") < 0);
    CHECK(STEP(outer,"../") < 0);
    CHECK(STEP(outer,"/tmp/") < 0);
    CHECK(STEP(outer,"inner/../../") < 0);
    // A replacement at the old name must not take over a live descriptor.
    CHECK(RUN(RENAMEAT,base,"outer",base,"moved") == 0);
    moved = 1;
    CHECK(RUN(MKDIRAT,base,"outer",0700,0) == 0);
    replacement = 1;
    again = STEP(outer,"inner/");
    valid = flags(again);
    CLOSE_FD(again);
    CHECK(valid);
    again = STEP(base,"outer/");
    valid = flags(again) && STEP(again,"inner/") == -2; // ENOENT on the replacement
    CLOSE_FD(again);
    CHECK(valid);
cleanup:
    if (replacement) CLEAN(RUN(UNLINKAT,base,"outer",REMOVEDIR,0));
    if (made_leaf) CLEAN(RUN(UNLINKAT,inner,"leaf",REMOVEDIR,0));
    CLOSE_FD(inner);
    CLOSE_FD(other);
    if (made_link) CLEAN(RUN(UNLINKAT,outer,"up",0,0));
    if (made_inner) CLEAN(RUN(UNLINKAT,outer,"inner",REMOVEDIR,0));
    CLOSE_FD(outer);
    if (made_outer) CLEAN(RUN(UNLINKAT,base,moved ? "moved" : "outer",REMOVEDIR,0));
    CLOSE_FD(base);
    CLEAN(RUN(UNLINKAT,FDCWD,name,REMOVEDIR,0));
    return result;
}

void _start(void) {
    int result = probe();
    if (!result) {
        static const char ok[] = "LXE_BENEATH_OK\n";
        RUN(WRITE,1,ok,sizeof(ok)-1,0);
    }
    RUN(EXIT,result,0,0,0);
    __builtin_unreachable();
}
