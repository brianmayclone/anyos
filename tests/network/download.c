/* Private guest probe. Verify every byte of deterministic HTTP responses
 * from the local test server through the native TCP syscalls. */
#include <stdint.h>
#include <sys/syscall.h>

static uint32_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall"
                     : "+a"(nr)
                     : "b"(a), "r"(arg2), "d"(c)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}

/* SYS_UPTIME_MS is cached by the timer interrupt. Use the calibrated TSC
 * directly so an RX-heavy guest cannot report a zero-length sample. */
static uint64_t cycles(void) {
    uint32_t hi, lo;
    __asm__ volatile("lfence; rdtsc" : "=a"(lo), "=d"(hi) :: "memory");
    return ((uint64_t)hi << 32) | lo;
}

static int download(int stream) {
    struct {
        unsigned char host[4];
        uint16_t port, pad;
        uint32_t timeout;
    } dest = {{10, 0, 2, 2}, SERVER_PORT, 0, 3000};
    uint32_t sock = call(SYS_TCP_CONNECT, (uintptr_t)&dest, 0, 0);
    if (sock == UINT32_MAX)
        return 1;
    char req[] = "GET /0 HTTP/1.1\r\nHost: 10.0.2.2\r\nConnection: close\r\n\r\n";
    req[5] += stream;
    uint32_t sent = call(SYS_TCP_SEND, sock, (uintptr_t)req, sizeof(req) - 1);
    int status = 2;
    if (sent == sizeof(req) - 1) {
        uint8_t buf[16384];
        uint32_t pos = 0, header = 0;
        int data = 0;
        status = 0;
        while (pos < PAYLOAD_SIZE && !status) {
            uint32_t n = call(SYS_TCP_RECV, sock, (uintptr_t)buf, sizeof buf);
            if (!n || n > sizeof buf) {
                status = 3;
                break;
            }
            for (uint32_t i = 0; i < n; i++) {
                if (!data) {
                    header = (header << 8) | buf[i];
                    data = header == 0x0d0a0d0a;
                    continue;
                }
                uint8_t expected = pos * 37 ^ (pos >> 8) ^ (pos >> 16) ^ stream;
                if (pos >= PAYLOAD_SIZE || buf[i] != expected) {
                    status = 4;
                    break;
                }
                pos++;
            }
        }
    }
    call(SYS_TCP_CLOSE, sock, 0, 0);
    return status;
}

static int run(int peers) {
    if (peers == 1)
        return download(0);
    uint32_t ids[4];
    for (int i = 0; i < peers; i++) {
        ids[i] = call(SYS_FORK, 0, 0, 0);
        if (!ids[i]) {
            call(SYS_EXIT, download(i), 0, 0);
            __builtin_unreachable();
        }
    }
    int result = 0;
    for (int i = 0; i < peers; i++) {
        int status = ids[i] == UINT32_MAX ? 5 : call(SYS_WAITPID, ids[i], 0, 0);
        if (status)
            result = status;
    }
    return result;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
    uint32_t hw[24];
    if (call(SYS_SYSINFO, 4, (uintptr_t)hw, sizeof hw) != sizeof hw || !hw[16]) {
        call(SYS_EXIT, 1, 0, 0);
        __builtin_unreachable();
    }
    int failed = 0;
    for (int round = 0; round < ROUNDS; round++) {
        for (int peers = 1; peers <= 4; peers += 3) {
            uint64_t start = cycles();
            int error = run(peers);
            uint32_t us = (cycles() - start) / hw[16];
            char row[] = "TCPBENCH n=0 err=0 us=0000000000\n";
            row[11] += peers;
            row[17] += error;
            for (int i = sizeof row - 3; i >= 22; i--) {
                row[i] += us % 10;
                us /= 10;
            }
            call(SYS_WRITE, 1, (uintptr_t)row, sizeof row - 1);
            if (error)
                failed = 1;
        }
    }
    call(SYS_EXIT, failed, 0, 0);
    __builtin_unreachable();
}
