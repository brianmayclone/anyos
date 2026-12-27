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

// What a program can record: the microphone, or what all programs of anyOS play
// together. anyOS asks the user for each before the first sound arrives. Until
// then, and without consent, there are no frames.
enum recording { FROM_MICROPHONE, FROM_SYSTEM };
bool recording_ask(enum recording from);
// Frames. With 0 sound may still come late. REFUSED_NOW if the user has refused
// or ended the recording, NOBODY_PLAYS if no program of anyOS plays.
enum { REFUSED_NOW = -1, NOBODY_PLAYS = -2 };
int recording_read(enum recording from, int16_t *frames, unsigned count);
void recording_end(enum recording from);
#endif
