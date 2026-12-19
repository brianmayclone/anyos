// Native TCP and DNS load generator for tcp_install.py. No Linux runtime lease.
#include <stdint.h>
#include <sys/syscall.h>

#define STREAMS 8
#define PAYLOAD (512 * 1024)

static uint32_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall" : "+a"(nr) : "b"(a), "r"(arg2), "d"(c)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}

static uint32_t now(void) { return call(SYS_UPTIME_MS, 0, 0, 0); }

static void report(char *line, unsigned length, uint32_t value) {
    for (unsigned i = 0; i < 8; ++i) {
        line[length - 2 - i] = '0' + value % 10;
        value /= 10;
    }
    call(SYS_WRITE, 1, (uintptr_t)line, length);
}
#define REPORT(text, value) do { char msg[] = text " 00000000\n"; report(msg, sizeof msg - 1, value); } while (0)

static int transfer(const uint32_t *sockets, uint32_t start) {
    uint8_t buf[8192];
    uint32_t got[STREAMS] = {0};
    for (uint8_t i = 0; i < STREAMS; ++i) {
        if (call(SYS_TCP_SEND, sockets[i], (uintptr_t)&i, 1) != 1)
            return 3;
    }
    unsigned active = STREAMS;
    while (active) {
        int work = 0;
        for (unsigned i = 0; i < STREAMS; ++i) {
            if (got[i] == PAYLOAD)
                continue;
            uint32_t n = call(SYS_TCP_RECV_AVAILABLE, sockets[i], 0, 0);
            if (!n)
                continue;
            if (n >= UINT32_MAX - 1)
                return 4;
            n = call(SYS_TCP_RECV, sockets[i], (uintptr_t)buf, sizeof buf);
            if (!n || n > sizeof buf || n > PAYLOAD - got[i])
                return 5;
            for (unsigned j = 0; j < n; ++j) {
                unsigned k = got[i]++;
                if (buf[j] != (uint8_t)(i * 13 + k + (k >> 8) + (k >> 16)))
                    return 6;
            }
            if (got[i] == PAYLOAD)
                --active;
            work = 1;
        }
        if (!work)
            call(SYS_SLEEP, 1, 0, 0);
        if (now() - start > 10000)
            return 7;
    }
    return 0;
}

static int exercise(void) {
    struct {
        uint8_t ip[4];
        uint16_t port, pad;
        uint32_t timeout;
    } address = {{10, 0, 2, 2}, PROBE_PORT, 0, 4000};
    uint32_t sockets[STREAMS];
#ifndef PERSISTENT
    uint8_t ip[4];
    uint32_t dns_start = now();
    if (call(SYS_NET_CONFIG, 13, 0, 0) ||
        call(SYS_NET_DNS, (uintptr_t)"www.debian.org", (uintptr_t)ip, 0))
        return 1;
    REPORT("DNS_OK", now() - dns_start);
#endif
    uint32_t start = now();
    for (unsigned i = 0; i < STREAMS; ++i) {
        sockets[i] = call(SYS_TCP_CONNECT, (uintptr_t)&address, 0, 0);
        if (sockets[i] == UINT32_MAX)
            return 2;
    }
    for (;;) {
        int error = transfer(sockets, start);
        if (error)
            return error;
#ifdef PERSISTENT
        REPORT("KEEP_OK", now() - start);
        call(SYS_SLEEP, 2000, 0, 0);
        start = now();
#else
        REPORT("TCP_OK", now() - start);
        for (unsigned i = 0; i < STREAMS; ++i)
            call(SYS_TCP_CLOSE, sockets[i], 0, 0);
        return 0;
#endif
    }
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    int code = exercise();
    if (code)
        REPORT("NET_FAIL", code);
    call(SYS_EXIT, code, 0, 0);
    __builtin_unreachable();
}
