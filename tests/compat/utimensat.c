/* Freestanding so both ABIs run on a clean LXE image without installing libc.
 * A nonzero exit status identifies the failed CHECK by its source line. */
#ifdef __i386__
#define NAME "ts32"
enum { UNLINK=10, GETUID=199, CHMOD=15, EXIT=1, WRITE=4, OPEN=5, CLOSE=6, RENAME=38, SYMLINK=83, FSYNC=118,
       STAT=195, LSTAT=196, FSTAT=197, UTIMENS=320, STATX=383, TIME64=412,
       UTIME=30, UTIMES=271, FUTIMESAT=299, ACCESS_OFF=64, MODIFY_OFF=72 };
#else
#define NAME "ts64"
enum { UNLINK=87, GETUID=102, CHMOD=90, EXIT=60, WRITE=1, OPEN=2, CLOSE=3, RENAME=82, SYMLINK=88, FSYNC=74,
       STAT=4, LSTAT=6, FSTAT=5, UTIMENS=280, STATX=332, TIME64=280,
       UTIME=132, UTIMES=235, FUTIMESAT=261, ACCESS_OFF=72, MODIFY_OFF=88 };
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
#define FILE_PATH "/opt/" NAME ".tmp"
#define REUSED "/opt/" NAME ".reused"
#define SAVED "/opt/" NAME ".saved"
#define LINK "/opt/" NAME ".link"

enum { CWD=-100, NOFOLLOW=0x100, EMPTY=0x1000, OMIT=0x3ffffffe, NOW=0x3fffffff,
       ATIME=1700000000, MTIME=1700000003 };
static unsigned int metadata[64];
static int matches(unsigned atime, unsigned mtime, unsigned nsec) {
    return metadata[ACCESS_OFF/4] == atime && metadata[MODIFY_OFF/4] == mtime
        && metadata[(MODIFY_OFF+sizeof(long))/4] == nsec;
}
static int extended(const char *file, unsigned mtime) {
    return call(STATX, CWD, (long)file, 0, 0x7ff, (long)metadata) == 0
        && metadata[16] == ATIME && metadata[17] == 0 && metadata[18] == 0
        && metadata[28] == mtime && metadata[29] == 0 && metadata[30] == 120000000;
}

static int probe(void) {
    long times[] = {ATIME + 1, 0, MTIME, 123456789};
    long found = RUN(STAT,SAVED,metadata,0,0);
    if (RUN(GETUID,0,0,0,0) != 0) {
        CHECK(found == 0);
        CHECK(RUN(UTIMENS,CWD,SAVED,times,0) == -1);
        CHECK(RUN(UTIMENS,CWD,SAVED,0,0) == -13);
        CHECK(extended(SAVED, MTIME));
        SAY("UTIMENS_PERMISSIONS_OK\n");
        return 0;
    }
    if (!found) {
        CHECK(matches(ATIME, MTIME, 120000000));
        CHECK(extended(SAVED, MTIME));
        CHECK(RUN(LSTAT,LINK,metadata,0,0) == 0 && matches(ATIME, MTIME+10, 0));
        SAY("UTIMENS_REMOUNT_OK\n");
        return 0;
    }
    CHECK(found == -2);
    long fd = RUN(OPEN,FILE_PATH,2|64|512,0644,0);
    CHECK(fd >= 0);
    CHECK(RUN(WRITE,fd,"test",4,0) == 4);
    CHECK(RUN(UTIMENS,fd,0,times,0) == 0);
    CHECK(RUN(FSTAT,fd,metadata,0,0) == 0 && matches(ATIME, MTIME, 120000000));
    CHECK(RUN(CLOSE,fd,0,0,0) == 0);
    fd = RUN(OPEN,FILE_PATH,0,0,0);
    CHECK(fd >= 0);
    CHECK(RUN(FSTAT,fd,metadata,0,0) == 0 && matches(ATIME, MTIME, 120000000));
    CHECK(extended(FILE_PATH, MTIME));
    long changed[] = {0, OMIT, MTIME+10, 0};
    CHECK(RUN(UTIMENS,fd,"",changed,EMPTY) == 0);
    CHECK(RUN(FSTAT,fd,metadata,0,0) == 0 && matches(ATIME, MTIME+10, 0));
    CHECK(RUN(SYMLINK,NAME ".tmp",LINK,0,0) == 0);
    long link = RUN(OPEN,LINK,010000000|0400000,0,0); /* O_PATH|O_NOFOLLOW */
    CHECK(link >= 0);
    CHECK(RUN(UTIMENS,link,"",times,EMPTY) == 0);
    CHECK(RUN(FSTAT,link,metadata,0,0) == 0 && matches(ATIME, MTIME, 120000000));
    CHECK(RUN(UTIMENS,CWD,LINK,changed,NOFOLLOW) == 0);
    CHECK(RUN(FSTAT,link,metadata,0,0) == 0 && matches(ATIME, MTIME+10, 0));
    CHECK(RUN(CLOSE,link,0,0,0) == 0);
    CHECK(RUN(LSTAT,LINK,metadata,0,0) == 0 && matches(ATIME, MTIME+10, 0));
    long dir = RUN(OPEN,"/opt",0200000,0,0);
    CHECK(dir >= 0);
    CHECK(RUN(UTIMENS,dir,NAME ".link",times,0) == 0);
    CHECK(extended(FILE_PATH, MTIME));
    CHECK(RUN(LSTAT,LINK,metadata,0,0) == 0 && matches(ATIME, MTIME+10, 0));
    long seconds[] = {ATIME, MTIME};
    long micros[] = {ATIME, 0, MTIME, 129999};
    CHECK(RUN(UTIME,FILE_PATH,seconds,0,0) == 0);
    CHECK(RUN(STAT,FILE_PATH,metadata,0,0) == 0 && matches(ATIME, MTIME, 0));
    CHECK(RUN(UTIMES,FILE_PATH,micros,0,0) == 0);
    CHECK(RUN(FUTIMESAT,dir,NAME ".tmp",micros,0) == 0);
    CHECK(extended(FILE_PATH, MTIME));
    CHECK(RUN(CLOSE,dir,0,0,0) == 0);
    long long advanced[] = {ATIME, 0, 2208988801LL, 123456789};
#ifdef __i386__
    advanced[3] |= 0x5555555500000000LL; /* i386 time64 has 32 bits of padding. */
#endif
    CHECK(RUN(TIME64,CWD,FILE_PATH,advanced,0) == 0);
    CHECK(extended(FILE_PATH, 2208988801u));
    long omit[] = {0, OMIT, 0, OMIT};
    long now[] = {0, NOW, 0, OMIT};
    long invalid[] = {ATIME, 0, MTIME, 1000000000};
#ifndef __i386__
    enum { INOTIFY_INIT1=294, ADD_WATCH=254, READ=0 };
    long notify = RUN(INOTIFY_INIT1,04000,0,0,0);
    CHECK(notify >= 0);
    long watch = RUN(ADD_WATCH,notify,FILE_PATH,7,0);
    CHECK(watch > 0);
#endif
    CHECK(RUN(UTIMENS,CWD,SAVED,omit,0) == 0);
    CHECK(RUN(UTIMENS,CWD,FILE_PATH,omit,0) == 0);
    CHECK(RUN(UTIMENS,CWD,SAVED,times,0) == -2);
    CHECK(RUN(UTIMENS,CWD,FILE_PATH,times,0x4000) == -22);
    CHECK(RUN(UTIMENS,CWD,FILE_PATH,invalid,0) == -22);
    CHECK(RUN(UTIMENS,CWD,FILE_PATH,1,0) == -14);
    CHECK(RUN(UTIMENS,fd,"",times,0) == -2);
    CHECK(RUN(UTIMENS,fd,"bad",times,0) == -20);
    CHECK(RUN(UTIMENS,-1,"bad",times,0) == -9);
    CHECK(RUN(UTIMENS,CWD,"/dev/null",times,0) == -95);
    CHECK(extended(FILE_PATH, 2208988801u));
    advanced[2] = 4294967296LL;
    CHECK(RUN(TIME64,CWD,FILE_PATH,advanced,0) == -75);
    CHECK(extended(FILE_PATH, 2208988801u));
#ifndef __i386__
    CHECK(RUN(READ,notify,metadata,sizeof(metadata),0) == -11);
#endif
    CHECK(RUN(UTIMENS,CWD,FILE_PATH,0,0) == 0);
#ifndef __i386__
    CHECK(RUN(READ,notify,metadata,sizeof(metadata),0) == 16);
    CHECK(metadata[0] == watch && metadata[1] == 4); /* IN_ATTRIB */
    CHECK(RUN(CLOSE,notify,0,0,0) == 0);
#endif
    CHECK(RUN(STAT,FILE_PATH,metadata,0,0) == 0 && metadata[MODIFY_OFF/4] > ATIME);
    CHECK(RUN(UTIMENS,CWD,FILE_PATH,times,0) == 0);
    CHECK(RUN(UTIMENS,CWD,FILE_PATH,now,0) == 0);
    CHECK(RUN(STAT,FILE_PATH,metadata,0,0) == 0 && metadata[ACCESS_OFF/4] > ATIME
          && metadata[MODIFY_OFF/4] == MTIME);
    CHECK(RUN(UTIMENS,CWD,FILE_PATH,times,0) == 0);
    /* Archives have files from 1970. exFAT begins in 1980. */
    long early[] = {0, 0, 1, 500000000};
    CHECK(RUN(UTIMENS,CWD,FILE_PATH,early,0) == 0);
    CHECK(RUN(STAT,FILE_PATH,metadata,0,0) == 0 && matches(315532800, 315532800, 0));
    CHECK(RUN(UTIMENS,CWD,FILE_PATH,times,0) == 0);
    long old = RUN(OPEN,REUSED,2|64|512,0644,0);
    CHECK(old >= 0);
    long handle = RUN(OPEN,REUSED,010000000,0,0);
    CHECK(handle >= 0);
    CHECK(RUN(UTIMENS,old,0,times,0) == 0);
    CHECK(RUN(UNLINK,REUSED,0,0,0) == 0);
    long replacement = RUN(OPEN,REUSED,2|64|512,0644,0);
    CHECK(replacement >= 0);
    CHECK(RUN(UTIMENS,replacement,0,changed,0) == 0);
    CHECK(RUN(UTIMENS,old,0,times,0) == -2);
    CHECK(RUN(UTIMENS,handle,"",times,EMPTY) == -2);
    CHECK(RUN(FSTAT,handle,metadata,0,0) == 0 && matches(ATIME, MTIME, 120000000));
    CHECK(RUN(FSTAT,old,metadata,0,0) == 0 && matches(ATIME, MTIME, 120000000));
    CHECK(RUN(FSTAT,replacement,metadata,0,0) == 0 && metadata[MODIFY_OFF/4] == MTIME+10);
    CHECK(RUN(CLOSE,replacement,0,0,0) == 0);
    CHECK(RUN(CLOSE,old,0,0,0) == 0);
    CHECK(RUN(CLOSE,handle,0,0,0) == 0);
    CHECK(RUN(CHMOD,FILE_PATH,0400,0,0) == 0);
    CHECK(RUN(FSYNC,fd,0,0,0) == 0);
    CHECK(RUN(CLOSE,fd,0,0,0) == 0);
    CHECK(RUN(RENAME,FILE_PATH,SAVED,0,0) == 0);
    CHECK(extended(SAVED, MTIME));
    SAY("UTIMENS_WRITE_OK\n");
    return 0;
}

void _start(void) {
    RUN(EXIT,probe(),0,0,0);
    __builtin_unreachable();
}
