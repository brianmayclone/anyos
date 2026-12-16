// Each independent thread keeps a distinct pattern in the high and low
// halves of YMM11 across sleeps, trap handling and scheduler preemption.
#include <stdint.h>
#include <sys/syscall.h>

static uint64_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall" : "+a"(nr) : "b"(a), "r"(arg2), "d"(c)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}
static __attribute__((noreturn)) void finish(int code) {
    call(SYS_EXIT,code,0,0);
    __builtin_unreachable();
}
static __attribute__((noreturn)) void exercise(void) {
    uint64_t expected[4], actual[4];
    const uint64_t self = call(SYS_GETPID, 0, 0, 0);
    for (unsigned i=0; i<128; ++i) {
        for (unsigned j=0; j<4; ++j)
            expected[j]=((uint64_t)&expected[0]<<16) ^ (i<<4) ^ j;
        __asm__ volatile("vmovdqu %0, %%ymm11" :: "m"(expected) : "ymm11");
        call(SYS_SLEEP,1,0,0);
        __asm__ volatile("vmovdqu %%ymm11, %0" : "=m"(actual));
        for (unsigned j=0; j<4; ++j) if (expected[j]!=actual[j]) finish(2);
        if (call(SYS_GETPID, 0, 0, 0) != self) finish(7);
    }
    finish(0);
}
#define log(s) call(SYS_WRITE,1,(uintptr_t)s,sizeof(s)-1)
static void check_identity(void) {
    const uint64_t self = call(SYS_GETPID, 0, 0, 0);
    if (!self || self >= 0x80000000) finish(7);
    const uint32_t start = call(SYS_UPTIME_MS, 0, 0, 0);
    for (unsigned i=0; i<250000; ++i) {
        if (call(SYS_GETPID, 0, 0, 0) != self) finish(7);
    }
    uint32_t ms = (uint32_t)call(SYS_UPTIME_MS, 0, 0, 0) - start;
    char s[] = "GETPID PASS 250000 calls in 0000000000 ms\n";
    for (unsigned i=0; i<10; ++i) {
        s[sizeof(s)-6-i] = '0' + ms%10;
        ms /= 10;
    }
    log(s);
}
#define N 12
static __attribute__((noreturn)) void failed_return(void) { finish(5); }
void _start(void) {
    check_identity();
    unsigned a,b,c,d;
    __asm__ volatile("cpuid" : "=a"(a),"=b"(b),"=c"(c),"=d"(d) : "a"(1),"c"(0));
    if ((c & (7u<<26)) != (7u<<26)) { log("YMM unavailable\n"); finish(0); }
    __asm__ volatile("xgetbv" : "=a"(a),"=d"(d) : "c"(0));
    if ((a & 7)!=7) finish(1);
    uintptr_t base=call(SYS_MMAP,N*16384,0,0);
    if (!base || base==UINT64_MAX) finish(6);
    uint64_t tids[N];
    for (unsigned i=0;i<N;++i){
        uint64_t tid=SYS_THREAD_CREATE;
        uintptr_t top=base+16384*(i+1)-8;
        *(uintptr_t *)top=(uintptr_t)failed_return;
        register uint64_t sp __asm__("r10")=top;
        __asm__ volatile("syscall" : "+a"(tid) : "b"(exercise), "r"(sp),
                        "d"("ymm"), "S"(3), "D"(100) : "memory","cc","rcx","r11");
        if (!tid || tid>=0x80000000) finish(3);
        tids[i]=tid;
    }
    for (unsigned i=0;i<N;++i) if (call(SYS_WAITPID,tids[i],0,0)!=0) finish(4);
    call(SYS_MUNMAP,base,N*16384,0);
    log("YMM PASS 12 threads x 128 sleeps\n");
    finish(0);
}
