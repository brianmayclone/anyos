// SPDX-License-Identifier: MIT
// Freestanding fixture, compiled three times for a disposable anyOS guest.
#if defined(PROBE_PE)
void mainCRTStartup(void) {
    // WXE NtTerminateProcess(NULL, 17).
    __asm__ volatile ("xor %%r10,%%r10; xor %%ecx,%%ecx; mov $17,%%edx; mov $1,%%eax; syscall; ud2"
                      ::: "r10", "rcx", "rdx", "rax", "r11", "memory");
    __builtin_unreachable();
}
#elif defined(PROBE_LINUX)
#include <unistd.h>
int main(void) {
    return fork() < 0 ? 18 : 1;
}
#else
#include <sys/syscall.h>
#include <stdint.h>

static uint32_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall" : "+a"(nr) : "b"(a), "r"(arg2), "d"(c), "S"(0)
                     : "memory", "cc", "rcx", "r11");
    return (uint32_t)nr;
}

#define CHECK(x) do { if (!(x)) return __LINE__; } while (0)
#define LIMIT(op,n) call(SYS_TASK_LIMIT,op,n,0)
#define RUN(abi,file) call(abi,(uintptr_t)file,0,0)
#define LXE "/System/var/lxe/rootfs/opt/tasklimit"
#define WXE "/System/bin/tasklimit.exe"

static int exercise(void) {
    CHECK(LIMIT(0,0) == UINT32_MAX);
    CHECK(!LIMIT(3,2) && LIMIT(1,0) == 1);
    uint32_t pid = call(SYS_FORK,0,0,0);
    if (!pid) {
        CHECK(LIMIT(0,0) == 2 && LIMIT(1,0) == 2);
        CHECK(LIMIT(3,3) == UINT32_MAX);
        CHECK(call(SYS_FORK,0,0,0) == UINT32_MAX);
        return 16;
    }
    CHECK(pid != UINT32_MAX && call(SYS_WAITPID,pid,0,0) == 16);
    CHECK(LIMIT(1,0) == 1 && LIMIT(2,0) == 1);
    pid = RUN(SYS_LXE_SPAWN,LXE);
    CHECK(pid != UINT32_MAX && call(SYS_WAITPID,pid,0,0) == 18);
    CHECK(LIMIT(1,0) == 1 && LIMIT(2,0) == 2);
    pid = RUN(SYS_WXE_SPAWN,WXE);
    CHECK(pid != UINT32_MAX && call(SYS_WAITPID,pid,0,0) == 17);
    CHECK(!LIMIT(3,1) && LIMIT(1,0) == 1);
    CHECK(RUN(SYS_WXE_SPAWN,WXE) == UINT32_MAX);
    CHECK(RUN(SYS_LXE_SPAWN,LXE) == UINT32_MAX);
    CHECK(RUN(SYS_SPAWN,"/System/bin/tasktest") == UINT32_MAX);
    CHECK(LIMIT(2,0) == 3);
    return 0;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    int code = exercise();
    if (!code) {
        const char line[] = "NATIVE TASK LIMIT PASS\n";
        call(SYS_WRITE,1,(uintptr_t)line,sizeof line-1);
    }
    call(SYS_EXIT,code,0,0);
    __builtin_unreachable();
}
#endif
