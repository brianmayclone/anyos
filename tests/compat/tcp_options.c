/* Direct Linux socket calls, with no libc in the guest. The process status
 * reports the line of the failed assertion. */
#ifdef __i386__
enum { EXIT=1, WRITE=4, READ=3, DUP=41, CLOSE=6, SOCKET=359, BIND=361, CONNECT=362,
       LISTEN=363, ACCEPT=364, GET=365, SET=366, NAME=367, SHUTDOWN=373 };
#else
enum { EXIT=60, WRITE=1, READ=0, DUP=32, CLOSE=3, SOCKET=41, BIND=49, CONNECT=42,
       LISTEN=50, ACCEPT=43, GET=55, SET=54, NAME=51, SHUTDOWN=48 };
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
#define OPTION(n,fd,p,len) call(n,fd,6,1,(long)(p),(long)(len))
static int query(long fd, int expected) {
    int value=-1, size=8;
    return OPTION(GET,fd,&value,&size)==0 && value==expected && size==4;
}

static unsigned char sent[4097], received[4097];
static int probe(int family) {
    int value=1, size=4;
    long udp=RUN(SOCKET,family,2,0,0);
    CHECK(udp >= 0);
    CHECK(OPTION(SET,udp,&value,4)==-92);
    CHECK(OPTION(GET,udp,&value,&size)==-92);
    CHECK(RUN(CLOSE,udp,0,0,0)==0);
    long client=RUN(SOCKET,family,1,6,0);
    CHECK(client>=0 && query(client,0));
    CHECK(OPTION(SET,-1,&value,4)==-9);
    CHECK(OPTION(SET,client,&value,2)==-22);
    CHECK(OPTION(SET,client,&value,-1)==-22);
    CHECK(OPTION(SET,client,1,4)==-14);
    CHECK(OPTION(GET,client,&value,1)==-14);
    CHECK(OPTION(GET,client,1,&size)==-14);
    size=-1;
    CHECK(OPTION(GET,client,&value,&size)==-22);
    size=0;
    CHECK(OPTION(GET,client,0,&size)==0 && size==0);
    long alias=RUN(DUP,client,0,0,0);
    CHECK(alias >= 0);
    value=9;
    CHECK(OPTION(SET,alias,&value,4)==0 && query(client,1));
    value=0x11223344; size=1;
    CHECK(OPTION(GET,client,&value,&size)==0 && size==1 && value==0x11223301);
#ifdef __i386__
    /* Older runtimes use socketcall(14/15) instead of direct calls. */
    long args[]={client,6,1,(long)&value,4};
    value=0;
    CHECK(RUN(102,14,args,0,0)==0 && query(alias,0));
    args[4]=(long)&size; value=-1; size=4;
    CHECK(RUN(102,15,args,0,0)==0 && value==0 && size==4);
    value=1;
    CHECK(OPTION(SET,client,&value,4)==0);
#endif
    CHECK(RUN(CLOSE,alias,0,0,0)==0 && query(client,1));
    long server=RUN(SOCKET,family,1,0,0);
    CHECK(server>=0 && query(server,0));
    unsigned char address[28]={0};
    address[0]=family;
    if (family==2) { address[4]=127; address[7]=1; }
    else address[23]=1;
    int len=family==2?16:28;
    CHECK(RUN(BIND,server,address,len,0)==0);
    value=1;
    CHECK(OPTION(SET,server,&value,4)==0);
    CHECK(RUN(LISTEN,server,3,0,0)==0);
    CHECK(RUN(NAME,server,address,&len,0)==0);
    CHECK(RUN(CONNECT,client,address,len,0)==0 && query(client,1));
    long peer=RUN(ACCEPT,server,0,0,0);
    CHECK(peer>=0 && query(peer,1));
    value=0;
    CHECK(OPTION(SET,server,&value,4)==0 && query(peer,1));
    CHECK(OPTION(SET,client,&value,4)==0 && query(client,0));
    for (unsigned i=0;i<sizeof(sent);i++) sent[i]=(unsigned char)(i*11+19);
    CHECK(RUN(WRITE,client,sent,1,0)==1);
    CHECK(RUN(WRITE,client,sent+1,3,0)==3);
    value=1;
    CHECK(OPTION(SET,client,&value,4)==0);
    CHECK(RUN(WRITE,client,sent+4,sizeof(sent)-4,0)==sizeof(sent)-4);
    CHECK(RUN(SHUTDOWN,client,1,0,0)==0);
    CHECK(RUN(WRITE,client,"x",1,0)==-32);
    unsigned total=0;
    while(total<sizeof(received)) {
        long n=RUN(READ,peer,received+total,sizeof(received)-total,0);
        CHECK(n>0);
        total+=n;
    }
    for (unsigned i=0;i<sizeof(sent);i++) CHECK(sent[i]==received[i]);
    CHECK(RUN(READ,peer,received,1,0)==0);
    CHECK(RUN(SHUTDOWN,peer,1,0,0)==0);
    CHECK(RUN(CLOSE,peer,0,0,0)==0);
    CHECK(RUN(CLOSE,client,0,0,0)==0);
    CHECK(RUN(CLOSE,server,0,0,0)==0);
    return 0;
}
void _start(void) {
    int status=probe(2);
    if (!status) {
        SAY("TCP_IPV4_OK\n");
        status=probe(10);
        if (!status) SAY("TCP_IPV6_OK\n");
    }
    RUN(EXIT,status,0,0,0);
    __builtin_unreachable();
}
