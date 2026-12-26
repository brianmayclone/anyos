// SPDX-License-Identifier: MIT
// The sound of anyOS, always 48 kHz stereo with 16 bits. The tests bring their own.
#ifndef LXE_SOUND_DEVICE_H
#define LXE_SOUND_DEVICE_H
#include <stdbool.h>
#include <stdint.h>

bool device_ready(void);
// Frames that were taken. Never waits.
unsigned device_play(const int16_t *frames, unsigned count);
// Frames that were not heard yet.
unsigned device_queued(void);

// anyOS asks the user before the first sound arrives. Until then, and without
// consent, there are no frames.
bool microphone_ask(void);
// Frames, or -1 if the user has refused or ended the recording.
int microphone_read(int16_t *frames, unsigned count);
void microphone_end(void);
#endif
