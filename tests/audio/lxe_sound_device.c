// SPDX-License-Identifier: MIT
// Devices for tests of lxe-sound: the output goes to a file at the speed of
// real sound, the microphone hears 1 kHz and the system 2 kHz unless
// SOUND_REFUSE is set. With SOUND_PAUSE other programs play for 0.3 s and are
// silent for 0.3 s in turn, with SOUND_LATE the output stops for 0.3 s of each
// second and catches up. SOUND_ASKED counts the questions.
#define _GNU_SOURCE
#include "device.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

static double seconds(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}

static double end, heard[2]; // of the output, and until when each recording was read
static unsigned long phase[2];

bool device_ready(void) { return true; }

unsigned device_play(const int16_t *frames, unsigned count) {
    static FILE *out;
    if (!out) out = fopen(getenv("SOUND_OUT"), "wb");
    if (end < seconds()) end = seconds();
    end += count / 48000.0;
    fwrite(frames, 4, count, out);
    fflush(out);
    return count;
}

unsigned device_queued(void) {
    double left = end - seconds();
    return left > 0 ? (unsigned)(left * 48000) : 0;
}

bool recording_ask(enum recording from) {
    const char *asked = getenv("SOUND_ASKED");
    FILE *f = asked ? fopen(asked, "a") : NULL;
    if (f) {
        fputs(from == FROM_SYSTEM ? "system\n" : "microphone\n", f);
        fclose(f);
    }
    heard[from] = seconds() + 0.1; // the user has to answer first
    return true;
}

int recording_read(enum recording from, int16_t *frames, unsigned count) {
    double now = seconds();
    if (now < heard[from]) return 0;
    if (getenv("SOUND_REFUSE")) return REFUSED_NOW;
    if (from == FROM_SYSTEM && getenv("SOUND_LATE") && fmod(now, 1) < 0.3) return 0;
    if (from == FROM_SYSTEM && getenv("SOUND_PAUSE") && fmod(now, 0.6) < 0.3) {
        heard[from] = now;
        return NOBODY_PLAYS;
    }
    unsigned ready = (unsigned)((now - heard[from]) * 48000);
    if (count > ready) count = ready;
    for (unsigned i = 0; i < count; ++i, ++phase[from])
        frames[2 * i] = frames[2 * i + 1] = (int16_t)(16000 * sin(phase[from] * 2 * M_PI * (from + 1) / 48));
    heard[from] += count / 48000.0;
    return (int)count;
}

void recording_end(enum recording from) { (void)from; }
