/* Freestanding LXE file resize probe. A nonzero status is a CHECK line. */
#ifdef __i386__
#define NAME "res32"
enum { GETUID=199, CHMOD=15, EXIT=1, READ=3, WRITE=4, OPEN=5, CLOSE=6, RENAME=38, SYMLINK=83,
       TRUNC=92, FTRUNC=93, TRUNC64=193, FTRUNC64=194, STAT=195, FSTAT=197, SIZE_OFF=44 };
#define LARGE(n,obj,lo,hi) RUN(n##64,obj,lo,hi,0)
#else
#define NAME "res64"
enum { GETUID=102, CHMOD=90, EXIT=60, READ=0, WRITE=1, OPEN=2, CLOSE=3, RENAME=82, SYMLINK=88,
       TRUNC=76, FTRUNC=77, STAT=4, FSTAT=5, SIZE_OFF=48 };
#define LARGE(n,obj,lo,hi) RUN(n,obj,((unsigned long)(hi) << 32) | (unsigned)(lo),0,0)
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
#define CHECK(cond) do { if (!(cond)) return __LINE__; } while (0)
#define SAY(s) RUN(WRITE,1,s,sizeof(s)-1,0)
#define PATH "/opt/" NAME ".tmp"
#define SAVED "/opt/" NAME ".saved"
#define LINK "/opt/" NAME ".link"

static unsigned metadata[64];
static int size_is(long nr, long object, unsigned size) {
    return RUN(nr,object,metadata,0,0) == 0 && metadata[SIZE_OFF/4] == size
        && metadata[SIZE_OFF/4 + 1] == 0;
}

static int probe(void) {
    if (RUN(GETUID,0,0,0,0) != 0) {
        CHECK(RUN(TRUNC,SAVED,1,0,0) == -13);
        CHECK(size_is(STAT,(long)SAVED,3));
        SAY("TRUNCATE_PERMISSIONS_OK\n");
        return 0;
    }
    CHECK(RUN(TRUNC,PATH,1,0,0) == -2);
    CHECK(RUN(TRUNC,"/opt",0,0,0) == -21);
    CHECK(RUN(FTRUNC,-1,0,0,0) == -9);
    long fd = RUN(OPEN,PATH,2|64|512,0644,0);
    CHECK(fd >= 0);
    CHECK(RUN(WRITE,fd,"abcdef",6,0) == 6);
    long ro = RUN(OPEN,PATH,0,0,0);
    CHECK(ro >= 0);
    CHECK(RUN(FTRUNC,ro,1,0,0) == -22);
    long handle = RUN(OPEN,PATH,010000000,0,0);
    CHECK(handle >= 0);
    CHECK(RUN(FTRUNC,handle,1,0,0) == -9);
    CHECK(RUN(CLOSE,handle,0,0,0) == 0);
    CHECK(RUN(TRUNC,PATH,-1,0,0) == -22);
    CHECK(RUN(FTRUNC,fd,-1,0,0) == -22);
    CHECK(LARGE(TRUNC,PATH,3,-1) == -22);
    CHECK(LARGE(FTRUNC,fd,3,-1) == -22);
    /* The test volume is smaller than 4 GiB. Never allocate the low word alone. */
    CHECK(LARGE(TRUNC,PATH,3,1) == -28);
    CHECK(LARGE(FTRUNC,fd,3,1) == -28);
    CHECK(size_is(STAT,(long)PATH,6));
    CHECK(RUN(SYMLINK,NAME ".tmp",LINK,0,0) == 0);
    CHECK(RUN(TRUNC,LINK,3,0,0) == 0);
    CHECK(size_is(FSTAT,ro,3));
    CHECK(size_is(FSTAT,fd,3));
    /* The writer should still be at offset 6. Restore that range as zeros. */
    CHECK(RUN(FTRUNC,fd,6,0,0) == 0);
    CHECK(RUN(WRITE,fd,"z",1,0) == 1);
    CHECK(LARGE(FTRUNC,fd,131075,0) == 0);
    CHECK(size_is(FSTAT,ro,131075));
    CHECK(size_is(STAT,(long)PATH,131075));
    static unsigned char data[131076];
    CHECK(RUN(READ,ro,data,sizeof(data),0) == 131075);
    CHECK(data[0]=='a' && data[1]=='b' && data[2]=='c' && data[6]=='z');
    for (unsigned i=3; i<131075; i++) CHECK(i==6 || data[i]==0);
    CHECK(LARGE(TRUNC,PATH,4,0) == 0);
    CHECK(size_is(FSTAT,fd,4));
    CHECK(RUN(RENAME,PATH,SAVED,0,0) == 0);
    CHECK(LARGE(FTRUNC,fd,3,0) == 0);
    CHECK(size_is(FSTAT,ro,3));
    CHECK(RUN(CLOSE,ro,0,0,0) == 0);
    CHECK(RUN(CLOSE,fd,0,0,0) == 0);
    CHECK(size_is(STAT,(long)SAVED,3));
    CHECK(RUN(CHMOD,SAVED,0400,0,0) == 0);
    SAY("TRUNCATE_OK\n");
    return 0;
}

void _start(void) {
    RUN(EXIT,probe(),0,0,0);
    __builtin_unreachable();
}
