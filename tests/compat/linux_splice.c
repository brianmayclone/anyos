// SPDX-License-Identifier: MIT
// Freestanding Linux pipe transfers for the x86-64 and i386 syscall ABIs.
#ifdef __i386__
enum { SPLICE=313, TEE=315, PIPE=42, ACTION=174, READ=3, WRITE=4, CLOSE=6, EXIT=1 };
#else
enum { SPLICE=275, TEE=276, PIPE=22, ACTION=13, READ=0, WRITE=1, CLOSE=3, EXIT=60 };
#endif
enum { NONBLOCK=2, INVALID=0x100, SIGPIPE=13, EAGAIN=11, EINVAL=22, ESPIPE=29, EPIPE=32 };

static long call(long n, long a, long b, long c, long d, long e, long f) {
#ifdef __i386__
    // Fetch the sixth argument before moving ESP, then save the frame pointer.
    __asm__ volatile ("pushl %6; pushl %%ebp; movl 4(%%esp), %%ebp; int $0x80; "
                      "popl %%ebp; addl $4, %%esp"
                      : "+a"(n) : "b"(a), "c"(b), "d"(c), "S"(d), "D"(e), "g"(f)
                      : "memory", "cc");
#else
    register long r10 __asm__("r10") = d;
    register long r8 __asm__("r8") = e;
    register long r9 __asm__("r9") = f;
    __asm__ volatile ("syscall" : "+a"(n) : "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8), "r"(r9)
                      : "rcx", "r11", "memory", "cc");
#endif
    return n;
}

#define RUN(n,a,b,c,d,e,f) call(n,(long)(a),(long)(b),(long)(c),(long)(d),(long)(e),(long)(f))
#define CHECK(test) do { if (!(test)) return __LINE__; } while (0)
#define MOVE(in,out,len,flags) RUN(SPLICE,in,0,out,0,len,flags)
#define COPY(in,out,len,flags) RUN(TEE,in,out,len,flags,0,0)
#define DROP(fd) CHECK(RUN(CLOSE,fd,0,0,0,0,0) == 0)

static int probe(void) {
    int a[2], b[2];
    char buf[8];
    long long offset = 123;
    CHECK(RUN(PIPE,a,0,0,0,0,0) == 0);
    CHECK(RUN(PIPE,b,0,0,0,0,0) == 0);
    CHECK(MOVE(a[0],b[1],0,INVALID) == 0);
    CHECK(COPY(a[0],b[1],0,INVALID) == -EINVAL);
    CHECK(MOVE(a[0],b[1],1,NONBLOCK) == -EAGAIN);
    CHECK(COPY(a[0],b[1],1,NONBLOCK) == -EAGAIN);
    CHECK(RUN(WRITE,a[1],"abcde",5,0,0,0) == 5);
    CHECK(MOVE(a[0],a[1],1,NONBLOCK) == -EINVAL);
    CHECK(COPY(a[0],a[1],1,NONBLOCK) == -EINVAL);
    CHECK(MOVE(a[0],b[1],1,INVALID|NONBLOCK) == -EINVAL);
    CHECK(COPY(a[0],b[1],1,INVALID|NONBLOCK) == -EINVAL);
    CHECK(RUN(SPLICE,a[0],&offset,b[1],0,1,NONBLOCK) == -ESPIPE);
    CHECK(RUN(SPLICE,a[0],0,b[1],&offset,1,NONBLOCK) == -ESPIPE);
    CHECK(offset == 123);

    // tee duplicates only the prefix. splice must still see that prefix.
    CHECK(COPY(a[0],b[1],2,NONBLOCK) == 2);
    CHECK(RUN(READ,b[0],buf,sizeof(buf),0,0,0) == 2 && buf[0] == 'a' && buf[1] == 'b');
    CHECK(MOVE(a[0],b[1],3,NONBLOCK) == 3);
    CHECK(RUN(READ,b[0],buf,sizeof(buf),0,0,0) == 3);
    CHECK(buf[0] == 'a' && buf[1] == 'b' && buf[2] == 'c');
    DROP(a[1]);
    CHECK(COPY(a[0],b[1],8,NONBLOCK) == 2);
    CHECK(RUN(READ,b[0],buf,sizeof(buf),0,0,0) == 2 && buf[0] == 'd' && buf[1] == 'e');
    CHECK(MOVE(a[0],b[1],8,NONBLOCK) == 2);
    CHECK(RUN(READ,b[0],buf,sizeof(buf),0,0,0) == 2 && buf[0] == 'd' && buf[1] == 'e');
    CHECK(MOVE(a[0],b[1],1,NONBLOCK) == 0);
    CHECK(COPY(a[0],b[1],1,NONBLOCK) == 0);
    DROP(a[0]);

    // SIG_IGN exposes EPIPE. Neither failed transfer may consume the byte.
    static const struct { long handler, flags, restorer; unsigned long long mask; } ignore =
        {1, 0, 0, 0};
    CHECK(RUN(ACTION,SIGPIPE,&ignore,0,8,0,0) == 0);
    CHECK(RUN(PIPE,a,0,0,0,0,0) == 0);
    DROP(b[0]);
    CHECK(RUN(WRITE,a[1],"x",1,0,0,0) == 1);
    CHECK(MOVE(a[0],b[1],1,NONBLOCK) == -EPIPE);
    CHECK(COPY(a[0],b[1],1,NONBLOCK) == -EPIPE);
    DROP(a[1]);
    CHECK(RUN(READ,a[0],buf,1,0,0,0) == 1 && buf[0] == 'x');
    CHECK(MOVE(a[0],b[1],1,NONBLOCK) == -EPIPE);
    CHECK(COPY(a[0],b[1],1,NONBLOCK) == -EPIPE);
    DROP(a[0]);
    DROP(b[1]);
    return 0;
}

void _start(void) {
    int result = probe();
    if (!result)
        RUN(WRITE,1,"LXE_SPLICE_OK\n",sizeof("LXE_SPLICE_OK\n")-1,0,0,0);
    RUN(EXIT,result,0,0,0,0,0);
    __builtin_unreachable();
}
