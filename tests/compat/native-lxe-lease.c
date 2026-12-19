// Regression for #1097. Run as lxeleases on a disposable anyOS LXE guest.
// clang -O2 -ffreestanding -fno-stack-protector -fno-pie -mno-red-zone -I include -c tests/compat/native-lxe-lease.c -o build/lease.o
// ld.lld -T libs/stdlib/link.ld --oformat=binary build/lease.o -o build/lxeleases
// Inject the binary as /System/bin/lxeleases. Expect LXE LEASE PASS and
// exit 0. Check that lxe status reports lxed-writer 0 after the holder exits.
// Hold a daemon write lease without changing the rootfs. The holder starts
// after 256 idle threads, beyond the old sysinfo snapshot limit.
#include <stdint.h>
#include <stdatomic.h>
#include <sys/syscall.h>

static uint32_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall" : "+a"(nr) : "b"(a), "r"(arg2), "d"(c), "S"(4), "D"(0)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}

static int request(const char *command, const char *expected) {
    uint32_t tid = call(SYS_GETPID, 0, 0, 0);
    char name[16] = "lxed-", digits[10], line[64], response[512];
    unsigned count = 0, len = 0;
    do {
        digits[count++] = '0' + tid % 10;
        tid /= 10;
    } while (tid);
    while (count) {
        name[5 + len] = digits[--count];
        line[len++] = digits[count];
    }
    line[len++] = '\t';
    while (*command)
        line[len++] = *command++;
    line[len++] = '\n';
    uint32_t reply = call(SYS_PIPE_CREATE, (uintptr_t)name, 0, 0);
    uint32_t daemon = call(SYS_PIPE_OPEN, (uintptr_t)"lxed", 0, 0);
    uint32_t n = 0;
    if (call(SYS_PIPE_WRITE, daemon, (uintptr_t)line, len) == len) {
        for (unsigned i = 0; i < 300 && !n; ++i) {
            call(SYS_SLEEP, 10, 0, 0);
            n = call(SYS_PIPE_READ, reply, (uintptr_t)response, sizeof response);
        }
    }
    call(SYS_PIPE_CLOSE, reply, 0, 0);
    if (n > sizeof response)
        return 0;
    for (unsigned i = 0; expected[i]; ++i)
        if (i >= n || response[i] != expected[i])
            return 0;
    return 1;
}

static atomic_int acquired;

static void idle(void) {
    for (;;)
        call(SYS_SLEEP, 60000, 0, 0);
}

static void holder(void) {
    atomic_store(&acquired, request("BEGIN_WRITE test", "OK\t") ? 1 : -1);
    idle();
}

static int exercise(void) {
    _Alignas(16) uintptr_t stacks[257][256];
    for (unsigned i = 0; i < 257; ++i) {
        uintptr_t entry = (uintptr_t)(i == 256 ? holder : idle);
        stacks[i][255] = (uintptr_t)idle;
        uint32_t tid = call(SYS_THREAD_CREATE, entry, (uintptr_t)&stacks[i][255], (uintptr_t)"hold");
        if (!tid || tid == UINT32_MAX)
            return 1;
    }
    for (unsigned i = 0; i < 400 && !atomic_load(&acquired); ++i)
        call(SYS_SLEEP, 10, 0, 0);
    if (atomic_load(&acquired) != 1)
        return 2;
    if (!request("BEGIN_RUN test", "BUSY\twriter="))
        return 3;
    if (!request("BEGIN_WRITE test", "BUSY\twriter="))
        return 4;
    return 0;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    int code = exercise();
    if (!code) {
        const char line[] = "LXE LEASE PASS\n";
        call(SYS_WRITE, 1, (uintptr_t)line, sizeof line - 1);
    }
    // Exit also tests dead-lease cleanup. Follow this with lxe status.
    call(SYS_EXIT, code, 0, 0);
    __builtin_unreachable();
}
