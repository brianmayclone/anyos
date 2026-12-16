// Test image only. A single loopback completion with an inert driver draft.
// No external inference, user secrets, model downloads, compilation or loading.
#include <sys/syscall.h>
#include <stdint.h>

static uint64_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall" : "+a"(nr) : "b"(a), "r"(arg2), "d"(c)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}
#define log(s) call(SYS_WRITE, 1, (uintptr_t)s, sizeof(s)-1)
#define send(s) call(SYS_TCP_SEND, fd, (uintptr_t)s, sizeof(s)-1)
static int contains(const char *p, const char *needle) {
    for (; *p; ++p) {
        unsigned i=0;
        while (needle[i] && p[i]==needle[i]) ++i;
        if (!needle[i]) return 1;
    }
    return 0;
}
static void finish(int code) {
    if (code) log("AI_FIXTURE_FAIL\n");
    call(SYS_EXIT,code,0,0);
    __builtin_unreachable();
}
void _start(void) {
    uint32_t server=call(SYS_TCP_LISTEN,11434,1,0), peer[3]={0};
    if (server==UINT32_MAX) finish(1);
    log("AI_FIXTURE_READY\n");
    if (call(SYS_TCP_ACCEPT,server,(uintptr_t)peer,0) || peer[1]!=0x0100007f) finish(2);
    uint32_t fd=peer[0];
    char req[8192];
    req[0]=0;
    unsigned n=0;
    while (!contains(req,"\r\n\r\n") || !contains(req,"\"stream\":false}")) {
        uint32_t got=call(SYS_TCP_RECV,fd,(uintptr_t)(req+n),sizeof req-n-1);
        if (!got || got>=sizeof req-n) finish(3);
        n+=got;
        req[n]=0;
    }
    if (!contains(req,"POST /v1/chat/completions HTTP/1.1") ||
        !contains(req,"\"model\":\"codertest\"") || !contains(req,"PCI 1b36:0005") ||
        contains(req,"uthorization") || contains(req,"api-key") || contains(req,"/Users/")) finish(4);
    log("AI_FIXTURE_REQUEST_OK\n");
    static const char body[]="{\"choices\":[{\"message\":{\"content\":\"// Test response only\\nextern fn init(api: *const KernelDriverApi, pci: *const PciDeviceC) -> i32 { -1 }\"}}]}";
    static const char hex[]="0123456789abcdef";
    char prefix[4]={hex[(sizeof body-1)>>4],hex[(sizeof body-1)&15],'\r','\n'};
    _Static_assert(sizeof body<=256,"two hex digits");
    send("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n");
    call(SYS_TCP_SEND,fd,(uintptr_t)prefix,sizeof prefix);
    send(body);
    send("\r\n0\r\n\r\n");
    call(SYS_TCP_CLOSE,fd,0,0);
    call(SYS_TCP_CLOSE,server,0,0);
    finish(0);
}
