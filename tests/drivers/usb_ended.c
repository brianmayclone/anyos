/* Private guest probe. With PRINTER it takes the place of the print service, the
 * only program that may write to a USB printer. Every block is made of one byte.
 * With MICROPHONE it records.
 * Otherwise it shows the images of a camera, which are made the same way. */
#include "../compat/native-start.h"
#include <stdint.h>
#include <sys/syscall.h>

/* SYS_CAMERA */
#define CAMERA 719
/* SYS_AUDIO_CTL */
#define AUDIO 121

static uint32_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c, uint64_t d) {
    register uint64_t arg2 __asm__("r10") = b;
    __asm__ volatile("syscall"
                     : "+a"(nr)
                     : "b"(a), "r"(arg2), "d"(c), "S"(d)
                     : "memory", "cc", "rcx", "r11");
    return nr;
}

static void say(const char *text) {
    uint32_t n = 0;
    while (text[n])
        n++;
    call(SYS_WRITE, 1, (uintptr_t)text, n, 0);
}

/* Emit the entire success record in one write, including the caller's TID. */
static void used(uint32_t tid) {
    char line[] = "T0000000000 USED it\n";
    unsigned pos = 11;
    do {
        line[--pos] = '0' + tid % 10;
        tid /= 10;
    } while (tid);
    line[--pos] = 'T';
    say(line + pos);
}

#if !defined(PRINTER) && !defined(MICROPHONE)
static int even(const uint8_t *data, uint32_t size) {
    for (uint32_t i = 1; i < size; i++)
        if (data[i] != data[0])
            return 0;
    return 1;
}
#endif

__attribute__((noreturn, used)) static void start(void) {
    static uint8_t block[4096];
    const uint32_t tid = call(SYS_GETPID, 0, 0, 0, 0);
#ifdef PRINTER
    for (uint8_t n = 1;; n++) {
        for (uint32_t i = 0; i < sizeof block; i++)
            block[i] = n;
        /* A printer that takes a rest gets what is left once more. */
        uint32_t at = 0;
        while (at < sizeof block) {
            uint32_t sent = call(SYS_PRINT_RPC, 8, PRINTER, (uintptr_t)block + at, sizeof block - at);
            if (sent > sizeof block - at)
                break;
            if (sent < sizeof block - at)
                say("RESTS\n");
            at += sent;
        }
        if (at == sizeof block)
            used(tid);
        else
            say("NOT POSSIBLE\n");
        call(SYS_SLEEP, 20, 0, 0, 0);
    }
#elif defined(MICROPHONE)
    for (;;) {
        while (call(AUDIO, 11, 0, 0, 0))
            call(SYS_SLEEP, 100, 0, 0, 0);
        say("ASKED for it\n");
        uint32_t n;
        while ((n = call(AUDIO, 12, (uintptr_t)block, sizeof block, 0)) != UINT32_MAX) {
            uint8_t sound = 0;
            for (uint32_t i = 0; i < n; i++)
                sound |= block[i];
            if (sound)
                used(tid);
            call(SYS_SLEEP, 20, 0, 0, 0);
        }
        say("NOT POSSIBLE\n");
    }
#else
    for (;;) {
        /* The request of an ended program lasts for up to five seconds. */
        while (call(CAMERA, 0, 0, 0, 0))
            call(SYS_SLEEP, 100, 0, 0, 0);
        say("ASKED for it\n");
        uint32_t n;
        while (!(n = call(CAMERA, 1, (uintptr_t)block, 16, 0)))
            call(SYS_SLEEP, 20, 0, 0, 0);
        while (n != UINT32_MAX) {
            n = call(CAMERA, 2, (uintptr_t)block, sizeof block, 0);
            if (n == sizeof block) {
                if (even(block, n))
                    used(tid);
                else
                    say("DAMAGED\n");
            }
        }
        say("NOT POSSIBLE\n");
    }
#endif
}
