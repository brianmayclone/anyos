// Private test image only. Keep 12 test-owned accessibility queues
// unresponsive while the MCP self-test starts a real Calculator after them.
#include <stdint.h>
#include <sys/syscall.h>

static uint32_t call(uint64_t nr, uintptr_t a, uintptr_t b, uintptr_t c) {
    register uintptr_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall" : "+a"(nr) : "b"(a), "r"(arg2), "d"(c), "S"(0)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}

static uint32_t spawn(const char *file, const char *args) {
    uint32_t tid = call(SYS_SPAWN, (uintptr_t)file, 0, (uintptr_t)args);
    return tid < 0x80000000u ? tid : 0;
}

static uint32_t queue(uint32_t tid) {
    char name[17] = "uiacc-";
    unsigned end = 6;
    do {
        name[end++] = '0' + tid % 10;
        tid /= 10;
    } while (tid);
    for (unsigned i = 6, j = end - 1; i < j; ++i, --j) {
        char c = name[i];
        name[i] = name[j];
        name[j] = c;
    }
    if (call(SYS_PIPE_OPEN, (uintptr_t)name, 0, 0)) return 0;
    uint32_t id = call(SYS_PIPE_CREATE, (uintptr_t)name, 0, 0);
    return id == UINT32_MAX ? 0 : id;
}

#define COUNT 12
void _start(void) {
    uint32_t sleepers[COUNT] = {0}, pipes[COUNT] = {0};
    uint32_t status = 1;
    for (unsigned i = 0; i < COUNT; ++i) {
        sleepers[i] = spawn("/System/bin/sleep", "sleep 60000");
        if (!sleepers[i]) goto cleanup;
        pipes[i] = queue(sleepers[i]);
        if (!pipes[i]) goto cleanup;
    }
    uint32_t child = spawn("/System/bin/ai", "ai selftest --desktop");
    if (child) status = call(SYS_WAITPID, child, 0, 0);
cleanup:
    for (unsigned i = 0; i < COUNT; ++i) {
        if (pipes[i]) {
            // Each endpoint must have received a request, even on a busy desktop.
            uint8_t byte;
            if (call(SYS_PIPE_READ, pipes[i], (uintptr_t)&byte, 1) != 1) status = 2;
            call(SYS_PIPE_CLOSE, pipes[i], 0, 0);
        }
        if (sleepers[i]) {
            call(SYS_KILL, sleepers[i], 0, 0);
            call(SYS_WAITPID, sleepers[i], 0, 0);
        }
    }
    call(SYS_EXIT, status, 0, 0);
    __builtin_unreachable();
}
