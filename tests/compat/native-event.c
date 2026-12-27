// Freestanding native x86-64 check for the compositor's event primitives.
// Timings are TSC ticks per complete operation on the same virtual machine.
#include <sys/syscall.h>
#include <stdint.h>

static uint64_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall"
                     : "+a"(nr)
                     : "b"(a), "r"(arg2), "d"(c)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}

static uint64_t ticks(void) {
    uint32_t lo, hi;
    __asm__ volatile("lfence; rdtsc" : "=a"(lo), "=d"(hi) :: "memory");
    return ((uint64_t)hi << 32) | lo;
}

static void number(char *end, uint64_t n) {
    for (unsigned i = 0; i < 10; ++i) {
        *--end = '0' + n % 10;
        n /= 10;
    }
}

static int receive(uint32_t ch, uint32_t sub, uint32_t seq) {
    uint32_t msg[5];
    for (int attempt = 0; attempt < 2; ++attempt) {
        if (call(SYS_EVT_CHAN_WAIT, ch, sub, 500)
            && call(SYS_EVT_CHAN_POLL, ch, sub, (uintptr_t)msg) == 1)
            return msg[0] == 0x3001 && msg[1] == seq && msg[2] == ~seq &&
                   msg[3] == ch && msg[4] == sub;
    }
    return 0;
}

static int send(uint32_t ch, uint32_t sub, uint32_t seq) {
    uint32_t msg[5] = {0x3001, seq, ~seq, ch, sub};
    return call(SYS_EVT_CHAN_EMIT_TO, ch, sub, (uintptr_t)msg) == 0;
}

static int exercise(void) {
    uint32_t ch = call(SYS_EVT_CHAN_CREATE, (uintptr_t)"event.test", 10, 0);
    uint32_t a = call(SYS_EVT_CHAN_SUBSCRIBE, ch, 0, 0);
    uint32_t b = call(SYS_EVT_CHAN_SUBSCRIBE, ch, 0, 0);
    if (!ch || !a || !b || a == b)
        return 1;

    enum { FAST = 4096, PING = 128 };
    uint32_t msg[5];
    uint64_t start = ticks();
    for (unsigned i = 0; i < FAST; ++i)
        if (call(SYS_EVT_CHAN_POLL, ch, a, (uintptr_t)msg))
            return 2;
    uint64_t poll = (ticks() - start) / FAST;
    start = ticks();
    for (unsigned i = 0; i < FAST; ++i)
        if (!send(ch, a, i) || !receive(ch, a, i))
            return 3;
    uint64_t queued = (ticks() - start) / FAST;
    if (call(SYS_EVT_CHAN_POLL, ch, b, (uintptr_t)msg))
        return 4;
    uint32_t pid = call(SYS_FORK, 0, 0, 0);
    if (pid == UINT32_MAX)
        return 5;
    if (pid == 0) {
        // What the parent subscribed to stays its own. Tell it where to answer.
        uint32_t own = call(SYS_EVT_CHAN_SUBSCRIBE, ch, 0, 0);
        if (!own || !send(ch, a, 0) || call(SYS_EVT_CHAN_POLL, ch, a, (uintptr_t)msg))
            return 6;
        uint32_t hello[5] = {0x3001, own};
        if (call(SYS_EVT_CHAN_EMIT_TO, ch, b, (uintptr_t)hello))
            return 6;
        for (unsigned i = 0; i <= PING; ++i)
            if (!receive(ch, own, i) || !send(ch, b, i))
                return 6;
        call(SYS_EXIT, 0, 0, 0);
        __builtin_unreachable();
    }
    if (!call(SYS_EVT_CHAN_WAIT, ch, b, 5000)
        || call(SYS_EVT_CHAN_POLL, ch, b, (uintptr_t)msg) != 1 || !receive(ch, a, 0))
        return 7;
    uint32_t child = msg[1];
    if (!send(ch, child, 0) || !receive(ch, b, 0))
        return 7;
    start = ticks();
    for (unsigned i = 1; i <= PING; ++i)
        if (!send(ch, child, i) || !receive(ch, b, i))
            return 8;
    uint64_t ping = (ticks() - start) / PING;
    if (call(SYS_WAITPID, pid, 0, 0) || call(SYS_EVT_CHAN_DESTROY, ch, 0, 0))
        return 9;

    char line[] = "NATIVE_EVENT_OK poll=0000000000 queued=0000000000 ping=0000000000\n";
    number(line + sizeof("NATIVE_EVENT_OK poll=0000000000") - 1, poll);
    number(line + sizeof("NATIVE_EVENT_OK poll=0000000000 queued=0000000000") - 1, queued);
    number(line + sizeof(line) - 2, ping);
    call(SYS_WRITE, 1, (uintptr_t)line, sizeof line - 1);
    return 0;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    int rc = exercise();
    if (rc) {
        char msg[] = "NATIVE_EVENT_FAILED 0\n";
        msg[sizeof(msg) - 3] += rc;
        call(SYS_WRITE, 1, (uintptr_t)msg, sizeof msg - 1);
    }
    call(SYS_EXIT, rc, 0, 0);
    __builtin_unreachable();
}
