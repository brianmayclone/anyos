// Freestanding anyOS x86-64 named-pipe test. Run on a disposable disk.
// The timings include complete native syscalls, in TSC ticks per poll or
// write/read pair. Functional checks are independent of timing.
#include <stdint.h>
#include <sys/syscall.h>

enum { CAP = 64 * 1024 };
// Flat fixtures have no ELF loader to materialize a trailing .bss.
static uint8_t input[CAP + 4096] __attribute__((aligned(4096))) = {1};
static uint8_t output[CAP + 4096] __attribute__((aligned(4096))) = {1};

static uint32_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall" : "+a"(nr) : "b"(a), "r"(arg2), "d"(c)
                     : "memory", "cc", "rcx", "r11");
    return (uint32_t)nr;
}

static uint64_t ticks(void) {
    uint32_t lo, hi;
    __asm__ volatile("lfence; rdtsc" : "=a"(lo), "=d"(hi) :: "memory");
    return ((uint64_t)hi << 32) | lo;
}

static uint32_t send(uint32_t pipe, unsigned n) {
    return call(SYS_PIPE_WRITE, pipe, (uintptr_t)(input + 4093), n);
}

static uint32_t receive(uint32_t pipe, unsigned n) {
    return call(SYS_PIPE_READ, pipe, (uintptr_t)(output + 4091), n);
}

static int matches(unsigned offset, unsigned n) {
    for (unsigned i = 0; i < n; ++i)
        if (input[4093 + ((offset + i) % CAP)] != output[4091 + i])
            return 0;
    return 1;
}

// Race registration against a writer on another CPU, then exercise a
// delayed close. The child never needs a polling loop to make progress.
static int check_wait(uint32_t pipe) {
    uint32_t ack = call(SYS_PIPE_CREATE, (uintptr_t)"pipe.fixture.ack", 0, 0);
    uint32_t child = call(SYS_FORK, 0, 0, 0);
    if (!ack || ack == UINT32_MAX || child == UINT32_MAX)
        return 0;
    if (!child) {
        for (unsigned i = 0; i < 512; ++i) {
            if (call(SYS_PIPE_WAIT_READABLE, pipe, 0, 0) != 1 ||
                receive(pipe, 1) != 1 || send(ack, 1) != 1)
                goto child_fail;
        }
        if (call(SYS_PIPE_WAIT_READABLE, pipe, 0, 0) != UINT32_MAX)
            goto child_fail;
        call(SYS_EXIT, 0, 0, 0);
        __builtin_unreachable();
    child_fail:
        call(SYS_PIPE_CLOSE, ack, 0, 0);
        call(SYS_EXIT, 1, 0, 0);
        __builtin_unreachable();
    }
    for (unsigned i = 0; i < 512; ++i) {
        if (send(pipe, 1) != 1 || call(SYS_PIPE_WAIT_READABLE, ack, 0, 0) != 1 ||
            receive(ack, 1) != 1)
            return 0;
    }
    call(SYS_SLEEP, 10, 0, 0);
    call(SYS_PIPE_CLOSE, pipe, 0, 0);
    if (call(SYS_WAITPID, child, 0, 0) || send(ack, 2) != 2)
        return 0;
    call(SYS_PIPE_SET_EOF, ack, 0, 0);
    int ok = call(SYS_PIPE_WAIT_READABLE, ack, 0, 0) == 1 &&
             receive(ack, 2) == 2 && call(SYS_PIPE_WAIT_READABLE, ack, 0, 0) == 0;
    call(SYS_PIPE_CLOSE, ack, 0, 0);
    return ok;
}

static int exercise(void) {
    uint32_t pipe = call(SYS_PIPE_CREATE, (uintptr_t)"pipe.fixture", 0, 0);
    if (!pipe || pipe == UINT32_MAX)
        return 1;
    for (unsigned i = 0; i < CAP; ++i)
        input[4093 + i] = (uint8_t)(i ^ (i >> 7));

    // Both buffers cross page boundaries. A short read must leave all
    // bytes outside the payload untouched, including in the stack path.
    const unsigned sizes[] = {1, 32, 255, 256, 257, 4096, CAP};
    for (unsigned i = 0; i < sizeof(sizes) / sizeof(sizes[0]); ++i) {
        unsigned n = sizes[i];
        output[4090] = 0x55;
        output[4091 + n] = 0xaa;
        if (send(pipe, n) != n || receive(pipe, CAP) != n || !matches(0, n) ||
            output[4090] != 0x55 || output[4091 + n] != 0xaa || receive(pipe, CAP))
            return 2;
    }

    // Fill the 256 KiB ring. A blocked atomic write may not leave a
    // prefix. Refill the gap, then drain across the circular boundary.
    for (int i = 0; i < 4; ++i)
        if (send(pipe, CAP) != CAP)
            return 3;
    if (receive(pipe, 17) != 17 || !matches(0, 17) ||
        send(pipe, 18) != 0 || send(pipe, 17) != 17)
        return 4;
    for (int i = 0; i < 4; ++i)
        if (receive(pipe, CAP + 1) != CAP || !matches(17, CAP))
            return 5;

    // anyUI polls 4 KiB per frame. Desktop MCP requests up to 16 KiB
    // plus a terminator. Include a large transfer as a regression check.
    const unsigned payload[] = {0, 0, 32, CAP};
    const unsigned capacity[] = {4096, 16385, 4096, CAP};
    char line[] = "NATIVE_PIPE_OK 0000000000 0000000000 0000000000 0000000000\n";
    for (unsigned i = 0; i < 4; ++i) {
        unsigned count = payload[i] == CAP ? 64 : 4096;
        uint64_t start = ticks();
        for (unsigned j = 0; j < count; ++j) {
            if (payload[i] && send(pipe, payload[i]) != payload[i])
                return 6;
            if (receive(pipe, capacity[i]) != payload[i])
                return 7;
        }
        uint64_t elapsed = (ticks() - start) / count;
        char *end = line + sizeof("NATIVE_PIPE_OK") + i * 11 + 10;
        for (int digit = 0; digit < 10; ++digit) {
            *--end = '0' + elapsed % 10;
            elapsed /= 10;
        }
        if (!matches(0, payload[i]))
            return 8;
    }
    if (!check_wait(pipe) || receive(pipe, 4096) != UINT32_MAX ||
        send(pipe, 32) != UINT32_MAX)
        return 9;
    call(SYS_WRITE, 1, (uintptr_t)line, sizeof line - 1);
    return 0;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    int rc = exercise();
    if (rc) {
        char line[] = "NATIVE_PIPE_FAILED 0\n";
        line[sizeof(line) - 3] += rc;
        call(SYS_WRITE, 1, (uintptr_t)line, sizeof line - 1);
    }
    call(SYS_EXIT, rc, 0, 0);
    __builtin_unreachable();
}
