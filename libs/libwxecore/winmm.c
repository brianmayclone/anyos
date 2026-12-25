// SPDX-License-Identifier: MIT
// winmm.dll for PE32+: the timer resolution and event sounds. win32/wave_out.c
// holds waveOut.
#include <stdint.h>
typedef uintptr_t Handle;
typedef uint32_t u32;
#define WIN(name, bytes) __declspec(dllexport)
#define API __declspec(dllexport) u32
#include "win32/timer_period.h"

// No event sounds yet. Stopping them always succeeds, playing one reports
// failure, as without a sound device.
API PlaySoundW(const uint16_t *name, Handle module, u32 flags) { return (void)module, (void)flags, !name; }
API PlaySoundA(const char *name, Handle module, u32 flags) { return (void)module, (void)flags, !name; }
API sndPlaySoundW(const uint16_t *name, u32 flags) { return (void)flags, !name; }
API sndPlaySoundA(const char *name, u32 flags) { return (void)flags, !name; }
