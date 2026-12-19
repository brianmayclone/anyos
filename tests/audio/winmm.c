// SPDX-License-Identifier: MIT
// Freestanding Win64 waveOut probe. Emit 2s of stereo 400/800 Hz PCM.
#include <stdint.h>
typedef unsigned U;
typedef uintptr_t Handle;
typedef struct {
    uint16_t tag, channels;
    U rate, bytes;
    uint16_t align, bits, extra;
} Format;
typedef struct {
    short *data;
    U size, recorded;
    Handle user;
    volatile U flags;
    U loops;
    Handle next, reserved;
} Header;
#define IMPORT __declspec(dllimport)
IMPORT U waveOutGetNumDevs(void);
IMPORT U waveOutOpen(Handle *, U, Format *, Handle, Handle, U);
IMPORT U waveOutPrepareHeader(Handle, Header *, U);
IMPORT U waveOutUnprepareHeader(Handle, Header *, U);
IMPORT U waveOutWrite(Handle, Header *, U);
IMPORT U waveOutReset(Handle);
IMPORT U waveOutClose(Handle);
IMPORT void Sleep(U);
IMPORT void ExitProcess(U);
static short pcm[48000 * 2];
static Header a = {pcm, sizeof pcm}, b = {pcm, sizeof pcm};
#define CHECK(c)                                                                                             \
    do {                                                                                                     \
        if (!(c))                                                                                            \
            ExitProcess(__LINE__);                                                                           \
    } while (0)
void start(void) {
    for (U i = 0; i < 48000; ++i) {
        for (U c = 0; c < 2; ++c) {
            int k = (i * (1 + c)) % 120;
            pcm[i * 2 + c] = 300 * ((k < 60 ? k : 120 - k) - 30);
        }
    }
    Handle id;
    Format f = {1, 2, 48000, 192000, 4, 16, 0};
    CHECK(waveOutGetNumDevs() == 1);
    CHECK(!waveOutOpen(0, ~0u, &f, 0, 0, 1));
    f.rate = 44100;
    CHECK(waveOutOpen(0, ~0u, &f, 0, 0, 1) == 32);
    f.rate = 48000;
    CHECK(!waveOutOpen(&id, ~0u, &f, 0, 0, 0));
    CHECK(waveOutWrite(id, &a, sizeof a) == 34);
    CHECK(!waveOutPrepareHeader(id, &a, sizeof a));
    CHECK(!waveOutPrepareHeader(id, &b, sizeof b));
    CHECK(!waveOutWrite(id, &a, sizeof a));
    CHECK(!waveOutWrite(id, &b, sizeof b));
    CHECK(waveOutClose(id) == 33);
    CHECK(waveOutUnprepareHeader(id, &a, sizeof a) == 33);
    for (U i = 0; !(b.flags & 1) && i < 1000; ++i)
        Sleep(5);
    CHECK((a.flags & 17) == 1 && (b.flags & 17) == 1);
    CHECK(!waveOutReset(id));
    CHECK(!waveOutUnprepareHeader(id, &a, sizeof a));
    CHECK(!waveOutUnprepareHeader(id, &b, sizeof b));
    CHECK(!waveOutClose(id));
    CHECK(waveOutClose(id) == 5);
    ExitProcess(0);
}
