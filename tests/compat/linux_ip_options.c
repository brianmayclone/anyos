// SPDX-License-Identifier: MIT
// IP_OPTIONS is a byte string. A fresh IPv4 socket without options must
// report zero bytes, including after accepting a local connection.
#ifdef __i386__
enum { SOCKET=359, BIND=361, CONNECT=362, LISTEN=363, ACCEPT4=364,
       GETSOCKOPT=365, SETSOCKOPT=366, GETSOCKNAME=367, CLOSE=6, WRITE=4, EXIT=1 };
#else
enum { SOCKET=41, BIND=49, CONNECT=42, LISTEN=50, ACCEPT4=288,
       GETSOCKOPT=55, SETSOCKOPT=54, GETSOCKNAME=51, CLOSE=3, WRITE=1, EXIT=60 };
#endif
enum { UNIX=1, INET=2, INET6=10, STREAM=1, DGRAM=2, IPPROTO_IP=0, IP_OPTIONS=4, EINVAL=22, EOPNOTSUPP=95, EFAULT=14 };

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

static int options(long fd) {
    static const int sizes[] = {0, 1, 40, -1};
    unsigned char bytes[40];
    for (unsigned i = 0; i < sizeof(bytes); ++i) bytes[i] = 0xa5;
    for (unsigned i = 0; i < sizeof(sizes) / sizeof(sizes[0]); ++i) {
        for (int null = 0; null <= 1; ++null) {
            struct { int length; unsigned guard; } arg = {sizes[i], 0x12345678};
            long result = RUN(GETSOCKOPT,fd,IPPROTO_IP,IP_OPTIONS,null ? 0 : bytes,&arg.length);
            if (sizes[i] < 0)
                CHECK(result == -EINVAL && arg.length == -1);
            else
                CHECK(result == 0 && arg.length == 0);
            CHECK(arg.guard == 0x12345678);
            for (unsigned j = 0; j < sizeof(bytes); ++j) CHECK(bytes[j] == 0xa5);
        }
    }
    CHECK(RUN(GETSOCKOPT,fd,IPPROTO_IP,IP_OPTIONS,bytes,0) == -EFAULT);
    CHECK(!RUN(SETSOCKOPT,fd,IPPROTO_IP,IP_OPTIONS,0,0));
#ifdef __i386__
    int size = 40;
    long args[] = {fd, IPPROTO_IP, IP_OPTIONS, (long)bytes, (long)&size};
    CHECK(!RUN(102,15,args,0,0,0) && !size && bytes[0] == 0xa5);
#endif
    return 0;
}

static int probe(void) {
    long tcp = RUN(SOCKET,INET,STREAM,0,0,0);
    long udp = RUN(SOCKET,INET,DGRAM,0,0,0);
    CHECK(tcp >= 0 && udp >= 0);
    CHECK(!options(tcp));
    CHECK(!options(udp));
    CHECK(!RUN(CLOSE,udp,0,0,0,0));

    for (int type = STREAM; type <= DGRAM; ++type) {
        long v6 = RUN(SOCKET,INET6,type,0,0,0);
        CHECK(v6 >= 0 && !options(v6));
        CHECK(!RUN(CLOSE,v6,0,0,0,0));
    }
    long local = RUN(SOCKET,UNIX,STREAM,0,0,0);
    int len = 4;
    CHECK(local >= 0);
    CHECK(RUN(GETSOCKOPT,local,IPPROTO_IP,IP_OPTIONS,0,&len) == -EOPNOTSUPP && len == 4);
    CHECK(RUN(SETSOCKOPT,local,IPPROTO_IP,IP_OPTIONS,0,0) == -EOPNOTSUPP);
    CHECK(!RUN(CLOSE,local,0,0,0,0));

    unsigned char addr[16] = {INET, 0, 0, 0, 127, 0, 0, 1};
    unsigned size = sizeof(addr);
    CHECK(!RUN(BIND,tcp,addr,size,0,0));
    CHECK(!RUN(LISTEN,tcp,1,0,0,0));
    CHECK(!RUN(GETSOCKNAME,tcp,addr,&size,0,0));
    CHECK(size == sizeof(addr) && (addr[2] || addr[3]));
    CHECK(addr[4] == 127 && !addr[5] && !addr[6] && addr[7] == 1);
    long client = RUN(SOCKET,INET,STREAM,0,0,0);
    CHECK(client >= 0 && !RUN(CONNECT,client,addr,size,0,0));
    long peer = RUN(ACCEPT4,tcp,0,0,0,0);
    CHECK(peer >= 0);
    CHECK(!options(peer));
    CHECK(!RUN(CLOSE,peer,0,0,0,0));
    CHECK(!RUN(CLOSE,client,0,0,0,0));
    CHECK(!RUN(CLOSE,tcp,0,0,0,0));
    return 0;
}

__attribute__((force_align_arg_pointer)) void _start(void) {
    int result = probe();
    static const char ok[] = "LXE_IP_OPTIONS_OK\n";
    if (!result) RUN(WRITE,1,ok,sizeof(ok)-1,0,0);
    RUN(EXIT,result,0,0,0,0);
    __builtin_unreachable();
}
