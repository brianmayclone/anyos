// SPDX-License-Identifier: MIT
#define _GNU_SOURCE
#include "device.h"
#include <errno.h>
#include <unistd.h>

// See the call in kernel/src/syscall/linux/mod.rs.
enum { PCM = 0x41595043, READY = 0, PLAY, QUEUED, ASK, READ, END, SYSTEM = 3 };

bool device_ready(void) { return syscall(PCM, READY) == 48000; }

unsigned device_play(const int16_t *frames, unsigned count) {
    long n = syscall(PCM, PLAY, frames, count > 4096 ? 4096 : count);
    return n > 0 ? n : 0;
}

unsigned device_queued(void) {
    long n = syscall(PCM, QUEUED);
    return n > 0 ? n : 0;
}

bool recording_ask(enum recording from) { return syscall(PCM, ASK + from * SYSTEM) == 0; }

int recording_read(enum recording from, int16_t *frames, unsigned count) {
    long n = syscall(PCM, READ + from * SYSTEM, frames, count > 1024 ? 1024 : count);
    return n >= 0 ? (int)n : errno == ENODATA ? NOBODY_PLAYS : REFUSED_NOW;
}

void recording_end(enum recording from) { syscall(PCM, END + from * SYSTEM); }
