// SPDX-License-Identifier: MIT
// Devices for tests of lxe-sound: the output goes to a file at the speed of
// real sound, the microphone hears 1 kHz unless SOUND_REFUSE is set.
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

static double end, heard; // of the output, and until when the microphone was read
static unsigned long phase;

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

bool microphone_ask(void) {
    heard = seconds() + 0.1; // the user has to answer first
    return true;
}

int microphone_read(int16_t *frames, unsigned count) {
    if (seconds() < heard) return 0;
    if (getenv("SOUND_REFUSE")) return -1;
    unsigned ready = (unsigned)((seconds() - heard) * 48000);
    if (count > ready) count = ready;
    for (unsigned i = 0; i < count; ++i, ++phase)
        frames[2 * i] = frames[2 * i + 1] = (int16_t)(16000 * sin(phase * 2 * M_PI / 48));
    heard += count / 48000.0;
    return (int)count;
}

void microphone_end(void) {}
