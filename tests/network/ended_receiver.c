/* Private guest probe. Programs are ended from outside while they receive.
 * Afterwards the network must still work for everybody else. */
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

/* Ask for a file and count what arrives. */
static uint32_t fetch(char file) {
    struct {
        unsigned char host[4];
        uint16_t port, pad;
        uint32_t timeout;
    } dest = {{10, 0, 2, 2}, SERVER_PORT, 0, 3000};
    uint32_t sock = call(SYS_TCP_CONNECT, (uintptr_t)&dest, 0, 0);
    if (sock == UINT32_MAX)
        return 0;
    char req[] = "GET /0 HTTP/1.1\r\nHost: 10.0.2.2\r\nConnection: close\r\n\r\n";
    req[5] = file;
    uint32_t total = 0;
    if (call(SYS_TCP_SEND, sock, (uintptr_t)req, sizeof(req) - 1) == sizeof(req) - 1) {
        static uint8_t buf[16384];
        for (;;) {
            uint32_t n = call(SYS_TCP_RECV, sock, (uintptr_t)buf, sizeof buf);
            if (!n || n > sizeof buf)
                break;
            total += n;
        }
    }
    call(SYS_TCP_CLOSE, sock, 0, 0);
    return total;
}

static void report(const char *what, uint32_t round) {
    char row[] = "ENDED 00000 ....\n";
    for (int i = 10; i >= 6; i--) {
        row[i] = '0' + round % 10;
        round /= 10;
    }
    for (int i = 0; i < 4; i++)
        row[12 + i] = what[i];
    call(SYS_WRITE, 1, (uintptr_t)row, sizeof row - 1);
}

__attribute__((noreturn, used)) static void start(void) {
    int failed = !fetch('s');
    uint32_t round = 0;
    for (; round < ROUNDS && !failed; round++) {
        uint32_t ids[CHILDREN];
        for (int i = 0; i < CHILDREN; i++) {
            ids[i] = call(SYS_FORK, 0, 0, 0);
            if (ids[i] == UINT32_MAX) {
                failed = 1;
            } else if (!ids[i]) {
                /* Without end, until somebody ends it */
                for (;;)
                    fetch('b');
            }
        }
        call(SYS_SLEEP, 20 + round * 7 % 41, 0, 0);
        for (int i = 0; i < CHILDREN; i++) {
            if (ids[i] == UINT32_MAX)
                continue;
            call(SYS_KILL, ids[i], 9, 0);
            call(SYS_WAITPID, ids[i], 0, 0);
        }
        /* A second attempt: one frame may be lost with the ended program. */
        if (failed)
            report("fork", round + 1);
        else if (!fetch('s') && !fetch('s'))
            failed = 1;
        if (failed || round % 100 == 99 || round + 1 == ROUNDS)
            report(failed ? "dead" : "good", round + 1);
    }
    call(SYS_EXIT, failed, 0, 0);
    __builtin_unreachable();
}
