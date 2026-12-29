/* Private guest probe. Traffic and silence in turns, for as long as it takes
 * an adapter, a neighbour entry or a switch to fall asleep. Every transfer is
 * checked, and the first one after a pause must work at once. */
#include "../compat/native-start.h"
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

/* 0 when all bytes arrived as they were sent */
static int fetch(char file, uint32_t bytes) {
    struct {
        unsigned char host[4];
        uint16_t port, pad;
        uint32_t timeout;
    } dest = {{10, 0, 2, 2}, SERVER_PORT, 0, 3000};
    uint32_t sock = call(SYS_TCP_CONNECT, (uintptr_t)&dest, 0, 0);
    if (sock == UINT32_MAX)
        return 1;
    char req[] = "GET /0 HTTP/1.1\r\nHost: 10.0.2.2\r\nConnection: close\r\n\r\n";
    req[5] = file;
    int status = call(SYS_TCP_SEND, sock, (uintptr_t)req, sizeof(req) - 1) == sizeof(req) - 1 ? 0 : 2;
    uint32_t pos = 0, header = 0;
    int data = 0;
    while (!status && (!data || pos < bytes)) {
        static uint8_t buf[16384];
        uint32_t n = call(SYS_TCP_RECV, sock, (uintptr_t)buf, sizeof buf);
        if (!n || n > sizeof buf) {
            status = 3;
            break;
        }
        for (uint32_t i = 0; i < n; i++) {
            if (!data) {
                header = (header << 8) | buf[i];
                data = header == 0x0d0a0d0a;
            } else if (pos >= bytes || buf[i] != (uint8_t)(pos * 37 ^ (pos >> 8) ^ (pos >> 16))) {
                status = 4;
                break;
            } else {
                pos++;
            }
        }
    }
    call(SYS_TCP_CLOSE, sock, 0, 0);
    return status;
}

static void report(uint32_t round, uint32_t seconds, int error) {
    char row[] = "SOAK round=0000 pause=000 err=0\n";
    for (int i = 14; i >= 11; i--, round /= 10)
        row[i] = '0' + round % 10;
    for (int i = 24; i >= 22; i--, seconds /= 10)
        row[i] = '0' + seconds % 10;
    row[30] = '0' + error;
    call(SYS_WRITE, 1, (uintptr_t)row, sizeof row - 1);
}

__attribute__((noreturn, used)) static void start(void) {
    static const uint32_t pauses[] = {5, 65, 20, 130};
    uint32_t begin = call(SYS_UPTIME_MS, 0, 0, 0), failed = 0;
    for (uint32_t round = 0; call(SYS_UPTIME_MS, 0, 0, 0) - begin < SECONDS * 1000u; round++) {
        uint32_t pause = pauses[round % 4];
        /* The first attempt after the pause counts. */
        int error = fetch('s', 64);
        for (int i = 0; i < 100 && !error; i++)
            error = fetch('s', 64);
        for (int i = 0; i < 8 && !error; i++)
            error = fetch('b', 4 * 1024 * 1024);
        report(round, pause, error);
        failed |= error;
        call(SYS_SLEEP, pause * 1000, 0, 0);
    }
    report(9999, 0, failed || fetch('s', 64));
    call(SYS_EXIT, 0, 0, 0);
    __builtin_unreachable();
}
