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
IMPORT U waveOutGetDevCapsW(Handle, void *, U);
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
static volatile U notifications;
static void notify(Handle id, U msg, Handle instance, Handle header, Handle unused) {
    CHECK(id && instance == 123 && !unused);
    if (msg == 0x3bb)
        CHECK(!notifications && !header);
    else if (msg == 0x3bc)
        CHECK(notifications == 3 && !header);
    else {
        CHECK(msg == 0x3bd && (notifications == 1 || notifications == 2));
        CHECK(header == (Handle)(notifications == 1 ? &a : &b));
        CHECK((((Header *)header)->flags & 17) == 1);
    }
    ++notifications;
}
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
    static uint16_t caps[43];
    caps[42] = 123;
    CHECK(waveOutGetDevCapsW(1, caps, sizeof caps) == 2);
    CHECK(!waveOutGetDevCapsW(0, caps, sizeof caps) && caps[4] == 'a' &&
          caps[36] == 0xcccc && caps[38] == 2 && caps[42] == 123);
    CHECK(!waveOutOpen(0, ~0u, &f, 0, 0, 1));
    f.rate = 44100;
    CHECK(waveOutOpen(0, ~0u, &f, 0, 0, 1) == 32);
    f.bytes = 176400;
    CHECK(!waveOutOpen(0, ~0u, &f, 0, 0, 1));
    Format mono = {1, 1, 22050, 44100, 2, 16, 0};
    CHECK(!waveOutOpen(0, ~0u, &mono, 0, 0, 1));
    Handle second;
    CHECK(!waveOutOpen(&second, ~0u, &mono, 0, 0, 0));
    mono.align = 4;
    CHECK(waveOutOpen(0, ~0u, &mono, 0, 0, 1) == 32);
    f.rate = 48000;
    f.bytes = 192000;
    CHECK(!waveOutOpen(&id, ~0u, &f, 0, 0, 0));
    CHECK(!waveOutClose(id));
    CHECK(!waveOutOpen(&id, ~0u, &f, (Handle)notify, 123, 0x30000) && notifications == 1);
    CHECK(waveOutWrite(id, &a, sizeof a) == 34);
    CHECK(!waveOutPrepareHeader(id, &a, sizeof a));
    CHECK(!waveOutPrepareHeader(id, &b, sizeof b));
    CHECK(!waveOutWrite(id, &a, sizeof a));
    CHECK(!waveOutWrite(id, &b, sizeof b));
    // Mix a non-integral number of 48 kHz frames over the main tone.
    // The mono header is two-byte aligned, but not four-byte aligned.
    static short silence[22051];
    static Header c = {silence, sizeof silence};
    CHECK(second != id && !waveOutPrepareHeader(second, &c, sizeof c));
    CHECK(!waveOutWrite(second, &c, sizeof c));
    CHECK(waveOutClose(second) == 33);
    CHECK(waveOutClose(id) == 33);
    CHECK(waveOutUnprepareHeader(id, &a, sizeof a) == 33);
    for (U i = 0; notifications != 3 && i < 1000; ++i)
        Sleep(5);
    CHECK((a.flags & 17) == 1 && (b.flags & 17) == 1);
    CHECK((c.flags & 17) == 1 && !waveOutUnprepareHeader(second, &c, sizeof c));
    CHECK(!waveOutClose(second));
    CHECK(!waveOutReset(id));
    CHECK(!waveOutUnprepareHeader(id, &a, sizeof a));
    CHECK(!waveOutUnprepareHeader(id, &b, sizeof b));
    CHECK(!waveOutClose(id));
    CHECK(notifications == 4 && waveOutClose(id) == 5);
    ExitProcess(0);
}
