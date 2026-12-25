// SPDX-License-Identifier: MIT
// The one owner of the kernel's sound queue in a process, seen by waveOut.
// PE32+ programs have no DirectSound, so waveOut feeds the queue itself. In
// PE32 programs both play at once and DirectSound's mixer owns the queue.
// All sizes are frames of 48 kHz, 16 bits and two channels.
#pragma once
#include "dispatcher.h"

#define SOUND_FAILED UINT32_MAX
#ifdef _M_IX86
// Takes up to `count` frames and returns how many, or SOUND_FAILED.
u32 sound_add(const int16_t *stereo, u32 count);
// Frames that were taken and that nobody has heard yet
u32 sound_pending(void);
// Frames that still wait for the mixer
u32 sound_waiting(void);
void sound_drop(void);
#else
DISPATCH_IMPORT u32 WxePlayback(u32, const void *, u32);
static inline u32 sound_add(const int16_t *stereo, u32 count) {
    u32 bytes = WxePlayback(1, stereo, count * 4);
    return bytes > count * 4 || bytes % 4 ? SOUND_FAILED : bytes / 4;
}
static inline u32 sound_pending(void) { return WxePlayback(5, NULL, 0); }
static inline u32 sound_waiting(void) { return sound_pending(); }
static inline void sound_drop(void) { WxePlayback(0, NULL, 0); }
#endif
