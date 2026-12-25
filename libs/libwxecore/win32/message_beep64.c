// SPDX-License-Identifier: MIT
#include "dispatcher.h"

// The guest has no Windows sound scheme. Use the default beep fallback:
// a short 750 Hz triangle with a soft attack and decay. The native mixer
// copies PCM before returning and continues playback asynchronously.
DISPATCH_IMPORT u32 WxePlayback(u32, const void *, u32);
int WIN(MessageBeep, 4) MessageBeep(u32 type) {
    (void)type;
    enum { FRAMES = 3072 };
    static uint8_t playing;
    static int16_t pcm[FRAMES * 2];
    if (WxePlayback(4, NULL, 0) != 1) {
        SetLastError(1167);
        return 0;
    }
    // Do not block or interrupt PCM already queued by the application.
    if (WxePlayback(5, NULL, 0) || __atomic_test_and_set(&playing, __ATOMIC_ACQUIRE)) {
        SetLastError(170);
        return 0;
    }
    for (int i = 0; i < FRAMES; ++i) {
        int phase = i % 64;
        int sample = phase < 32 ? phase - 16 : 48 - phase;
        int envelope = i < 192 ? i : (FRAMES - i) / 15;
        pcm[i * 2] = pcm[i * 2 + 1] = (int16_t)(sample * envelope);
    }
    u32 accepted = WxePlayback(1, pcm, sizeof pcm);
    if (accepted != sizeof pcm) SetLastError(29);
    __atomic_clear(&playing, __ATOMIC_RELEASE);
    return accepted == sizeof pcm;
}
