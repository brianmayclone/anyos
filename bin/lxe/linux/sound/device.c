// SPDX-License-Identifier: MIT
#define _GNU_SOURCE
#include "device.h"
#include <unistd.h>

// See the call in kernel/src/syscall/linux/mod.rs.
enum { PCM = 0x41595043, READY = 0, PLAY, QUEUED, ASK, READ, END };

bool device_ready(void) { return syscall(PCM, READY) == 48000; }

unsigned device_play(const int16_t *frames, unsigned count) {
    long n = syscall(PCM, PLAY, frames, count > 4096 ? 4096 : count);
    return n > 0 ? n : 0;
}

unsigned device_queued(void) {
    long n = syscall(PCM, QUEUED);
    return n > 0 ? n : 0;
}

bool microphone_ask(void) { return syscall(PCM, ASK) == 0; }

int microphone_read(int16_t *frames, unsigned count) {
    long n = syscall(PCM, READ, frames, count > 1024 ? 1024 : count);
    return n < 0 ? -1 : (int)n;
}

void microphone_end(void) { syscall(PCM, END); }
