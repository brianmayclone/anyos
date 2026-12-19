// SPDX-License-Identifier: MIT
// Exercise the real ioplug callback with deterministic kernel backpressure.
#define _GNU_SOURCE
#include <assert.h>
#include <stdarg.h>
#include <unistd.h>
static long write_pcm(long, ...);
static int wait_pcm(useconds_t);
#define syscall write_pcm
#define usleep wait_pcm
#include "../../bin/lxe/linux/alsa/pcm.c"
#undef syscall
#undef usleep

static unsigned char samples[4 * 5004];
static unsigned written, waits, calls;
static const long *results;
static unsigned limit;

static long write_pcm(long nr, ...) {
    assert(nr == ANYOS_PCM && calls < limit);
    va_list ap;
    va_start(ap, nr);
    assert(va_arg(ap, int) == 1);
    assert(va_arg(ap, const unsigned char *) == samples + 4 * (4 + written));
    snd_pcm_uframes_t count = va_arg(ap, snd_pcm_uframes_t);
    va_end(ap);
    assert(count > 0 && count <= 4096);
    long n = results ? results[calls] : 0;
    calls++;
    if (n < 0) {
        errno = EIO;
        return -1;
    }
    assert((snd_pcm_uframes_t)n <= count);
    written += n;
    return n;
}

static int wait_pcm(useconds_t micros) {
    assert(micros == 2000);
    waits++;
    return 0;
}

static void check(int nonblock, unsigned frames, const long *responses,
                  unsigned attempts, unsigned sleeps, long expected) {
    struct output out = {0};
    out.io.nonblock = nonblock;
    out.io.private_data = &out;
    snd_pcm_channel_area_t area = {.addr = samples, .first = 32, .step = 32};
    written = waits = calls = 0;
    results = responses;
    limit = attempts;
    assert(transfer(&out.io, &area, 3, frames) == expected);
    assert(out.submitted == written && written == (expected > 0 ? expected : 0));
    assert(waits == sleeps && calls == attempts);
}

int main(void) {
    check(0, 1200, (long[]){496, 0, 704}, 3, 1, 1200);
    check(0, 5000, (long[]){4096, 904}, 2, 0, 5000);
    check(0, 1200, NULL, 1000, 999, -ETIMEDOUT);
    check(0, 1200, (long[]){-1}, 1, 0, -EIO);
    check(0, 1200, (long[]){496, -1}, 2, 0, 496);
    check(1, 1200, (long[]){496}, 1, 0, 496);
    check(1, 1200, (long[]){0}, 1, 0, -EAGAIN);
    check(1, 0, NULL, 0, 0, 0);
    puts("ALSA transfer: 8 cases passed");
    return 0;
}
