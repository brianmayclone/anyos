/* Direct Linux socket calls, with no libc in the guest. The process status
 * reports the line of the failed assertion. */
#ifdef __i386__
enum { CLOCK=265, POLL=168, EXIT=1, WRITE=4, READ=3, DUP=41, CLOSE=6, SOCKET=359, BIND=361, CONNECT=362,
       LISTEN=363, ACCEPT=364, GET=365, SET=366, NAME=367, SHUTDOWN=373 };
#else
enum { CLOCK=228, POLL=7, EXIT=60, WRITE=1, READ=0, DUP=32, CLOSE=3, SOCKET=41, BIND=49, CONNECT=42,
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

static int set(long fd,int level,int opt,int value) {
    return call(SET,fd,level,opt,(long)&value,4);
}
static int get(long fd,int level,int opt) {
    int value=-1, size=4;
    return call(GET,fd,level,opt,(long)&value,(long)&size)==0 && size==4 ? value : -1;
}
static unsigned char sent[4097], received[4097];
static int probe(int family) {
    int value=1, size=4;
    long udp=RUN(SOCKET,family,2,0,0);
    CHECK(udp >= 0);
    CHECK(OPTION(SET,udp,&value,4)==-92);
    CHECK(set(udp,6,18,1)==-92);
    CHECK(set(udp,6,4,30)==-92);
    CHECK(OPTION(GET,udp,&value,&size)==-92);
    CHECK(RUN(CLOSE,udp,0,0,0)==0);
    long client=RUN(SOCKET,family,1,6,0);
    CHECK(client>=0 && query(client,0));
    CHECK(get(client,6,4)==7200 && get(client,6,5)==75 && get(client,6,6)==9);
    for (int opt=4;opt<=6;opt++) {
        int max=opt==6?127:32767;
        CHECK(set(client,6,opt,max)==0 && get(client,6,opt)==max);
        CHECK(set(client,6,opt,max+1)==-22 && set(client,6,opt,0)==-22);
        CHECK(set(client,6,opt,-1)==-22 && get(client,6,opt)==max);
    }
    CHECK(get(client,1,9)==0 && get(client,6,18)==0);
    CHECK(set(client,6,18,-1)==-22);
    CHECK(call(SET,client,1,9,1,4)==-14);
    CHECK(call(SET,client,6,18,(long)&value,2)==-22);
    CHECK(set(client,6,18,1500)==0 && set(client,1,9,7)==0);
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
    CHECK(set(alias,6,4,30)==0 && set(alias,6,5,12)==0 && set(alias,6,6,3)==0);
    CHECK(get(alias,6,18)==1500 && get(alias,1,9)==1);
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
    CHECK(set(server,1,9,1)==0 && set(server,6,18,3750)==0);
    CHECK(set(server,6,4,11)==0 && set(server,6,5,4)==0 && set(server,6,6,2)==0);
    CHECK(RUN(LISTEN,server,3,0,0)==0);
    CHECK(RUN(NAME,server,address,&len,0)==0);
    CHECK(RUN(CONNECT,client,address,len,0)==0 && query(client,1));
    long peer=RUN(ACCEPT,server,0,0,0);
    CHECK(peer>=0 && query(peer,1));
    CHECK(get(client,6,4)==30 && get(client,6,5)==12 && get(client,6,6)==3);
    CHECK(get(peer,6,4)==11 && get(peer,6,5)==4 && get(peer,6,6)==2);
    CHECK(set(peer,6,4,2)==0 && get(peer,6,4)==2 && get(server,6,4)==11);
    CHECK(get(peer,1,9)==1 && get(peer,6,18)==3750);
    CHECK(get(client,6,18)==1500 && get(client,1,9)==1);
    CHECK(set(peer,1,9,0)==0 && set(peer,6,18,0)==0);
    CHECK(get(peer,1,9)==0 && get(peer,6,18)==0);
    CHECK(get(server,1,9)==1 && get(server,6,18)==3750);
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
/* XCB closes the write half before close(). The opposite endpoint still
 * needs its FIN acknowledged. Both ends run on one guest thread here. */
static int close_sequence(int family) {
    unsigned char address[28]={0};
    int len=family==2?16:28;
    address[0]=family;
    if (family==2) { address[4]=127; address[7]=1; }
    else address[23]=1;
    long server=RUN(SOCKET,family,1,6,0);
    CHECK(server>=0 && RUN(BIND,server,address,len,0)==0);
    CHECK(RUN(LISTEN,server,3,0,0)==0 && RUN(NAME,server,address,&len,0)==0);
    long before[2], after[2];
    CHECK(RUN(CLOCK,1,before,0,0)==0);
    for (int i=0;i<8;i++) {
        long client=RUN(SOCKET,family,1,6,0);
        CHECK(client>=0 && RUN(CONNECT,client,address,len,0)==0);
        long peer=RUN(ACCEPT,server,0,0,0);
        CHECK(peer>=0);
        if (i%2==0) CHECK(RUN(SHUTDOWN,client,1,0,0)==0);
        CHECK(RUN(CLOSE,client,0,0,0)==0);
        CHECK(RUN(READ,peer,received,1,0)==0);
        CHECK(RUN(CLOSE,peer,0,0,0)==0);
    }
    CHECK(RUN(CLOCK,1,after,0,0)==0);
    /* A missing final ACK used to stall each close for 500 ms. */
    CHECK((after[0]-before[0])*1000+(after[1]-before[1])/1000000<1500);
    CHECK(RUN(CLOSE,server,0,0,0)==0);
    return 0;
}

/* Let a real loopback peer advertise a zero receive window. The kernel
 * retains the unsent tail until the user timeout expires. */
static unsigned char block[65536];
static int stalled_peer(void) {
    long server=RUN(SOCKET,2,1,0,0);
    long client=RUN(SOCKET,2,1,0,0);
    unsigned char address[16]={2,0,0,0,127,0,0,1};
    int len=sizeof(address);
    CHECK(server>=0 && client>=0);
    CHECK(RUN(BIND,server,address,len,0)==0);
    CHECK(RUN(LISTEN,server,1,0,0)==0);
    CHECK(RUN(NAME,server,address,&len,0)==0);
    CHECK(RUN(CONNECT,client,address,len,0)==0);
    long peer=RUN(ACCEPT,server,0,0,0);
    CHECK(peer>=0);
    CHECK(set(client,6,18,200)==0);
    int window=get(peer,1,8);
    CHECK(window>0 && window<=16*1024*1024);
    for (int i=0;i<=window;i+=sizeof(block)) {
        CHECK(RUN(WRITE,client,block,sizeof(block),0)==sizeof(block));
    }
    struct { int fd; short events, revents; } watch={client,1,0};
    CHECK(get(client,1,4)==0);
    CHECK(RUN(POLL,&watch,1,50,0)==0);
    CHECK(RUN(POLL,&watch,1,1800,0)==1 && (watch.revents & 8));
    CHECK(get(client,1,4)==110);
    CHECK(get(client,1,4)==0);
    CHECK(RUN(WRITE,client,"x",1,0)==-32);
    CHECK(RUN(CLOSE,client,0,0,0)==0);
    CHECK(RUN(CLOSE,peer,0,0,0)==0);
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
    if (!status) {
        status=close_sequence(2);
        if (!status) status=close_sequence(10);
        if (!status) SAY("TCP_CLOSE_OK\n");
    }
    if (!status) {
        status=stalled_peer();
        if (!status) SAY("TCP_USER_TIMEOUT_OK\n");
    }
    RUN(EXIT,status,0,0,0);
    __builtin_unreachable();
}
