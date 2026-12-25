// SPDX-License-Identifier: MIT
// waveOut in both widths: capabilities, 8 and 16 bits, messages to a function
// and an event, position, pause, volume and two outputs at once.
// Exits with 0, 20 without a sound device, or the number of the failed check.
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport)
#define STD __stdcall
typedef struct { W tag, channels; U rate, bytes; W align, bits, extra; } Format;
typedef struct Header { void *data; U size, recorded; H user; U flags, loops; struct Header *next; H reserved; } Header;
typedef struct { U type, value, rest; } Time;
API __declspec(noreturn) void STD ExitProcess(U);
API H STD CreateEventW(void *, int, int, const W *);
API U STD WaitForSingleObject(H, U);
API void STD Sleep(U);
API U STD waveOutGetNumDevs(void);
API U STD waveOutGetDevCapsA(H, void *, U);
API U STD waveOutGetDevCapsW(H, void *, U);
API U STD waveOutOpen(H *, U, const Format *, H, H, U);
API U STD waveOutClose(H);
API U STD waveOutReset(H);
API U STD waveOutPause(H);
API U STD waveOutRestart(H);
API U STD waveOutPrepareHeader(H, Header *, U);
API U STD waveOutUnprepareHeader(H, Header *, U);
API U STD waveOutWrite(H, Header *, U);
API U STD waveOutGetPosition(H, Time *, U);
API U STD waveOutSetVolume(H, U);
API U STD waveOutGetVolume(H, U *);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
enum { DONE = 1, QUEUED = 16, FRAMES = 22050, RATE = 22050 };

static volatile U opened, finished, closed;
static volatile H context;
static void STD message(H out, U code, H instance, H first, H second) {
    (void)out, (void)first, (void)second;
    context = instance;
    if (code == 0x3bb) ++opened;
    if (code == 0x3bd) ++finished;
    if (code == 0x3bc) ++closed;
}
static short tone[FRAMES];
static unsigned char low[FRAMES];
static Header a = {.data = tone, .size = sizeof tone}, b = {.data = low, .size = sizeof low};
static int done(const volatile Header *h) { return (h->flags & (DONE | QUEUED)) == DONE; }

void mainCRTStartup(void) {
    Format wide = {1, 1, RATE, RATE * 2, 2, 16, 0}, small = {1, 1, RATE, RATE, 1, 8, 0}, bad = wide;
    char ansi[52] = {0};
    W text[42] = {0};
    H one = 0, two = 0, event = CreateEventW(0, 0, 0, 0);
    if (!waveOutGetNumDevs()) ExitProcess(20);
    CHECK(1, !waveOutGetDevCapsA(0, ansi, sizeof ansi) && ansi[8] && !waveOutGetDevCapsW(0, text, sizeof text) && text[4] == ansi[8]);
    bad.bits = 24;
    CHECK(2, waveOutOpen(&one, 0xffffffff, &bad, 0, 0, 0) == 32 && !waveOutOpen(0, 0xffffffff, &wide, 0, 0, 1));
    CHECK(3, !waveOutOpen(&one, 0xffffffff, &wide, (H)message, 77, 0x30000) && opened == 1 && context == 77);
    CHECK(4, !waveOutOpen(&two, 0, &small, event, 0, 0x50000));
    for (U i = 0; i < FRAMES; ++i) {
        tone[i] = (short)(i / 25 % 2 ? 6000 : -6000);
        low[i] = (unsigned char)(i / 40 % 2 ? 148 : 108);
    }
    CHECK(5, waveOutWrite(one, &a, sizeof a) == 34); // not prepared
    CHECK(6, !waveOutPrepareHeader(one, &a, sizeof a) && !waveOutPrepareHeader(two, &b, sizeof b));
    U volume = 0;
    CHECK(7, !waveOutSetVolume(one, 0x80004000) && !waveOutGetVolume(one, &volume) && volume == 0x80004000);
    CHECK(8, !waveOutWrite(one, &a, sizeof a) && !waveOutWrite(two, &b, sizeof b));
    CHECK(9, waveOutClose(one) == 33); // still playing
    Sleep(400);
    Time now = {2, 0, 0};
    CHECK(10, !waveOutGetPosition(one, &now, sizeof now) && now.type == 2 && now.value > 0 && now.value < FRAMES);
    CHECK(11, !waveOutPause(one));
    Sleep(300); // what was handed over still plays
    U before = 0;
    waveOutGetPosition(one, &now, sizeof now), before = now.value;
    Sleep(300);
    CHECK(12, !waveOutGetPosition(one, &now, sizeof now) && now.value == before && !done(&a));
    WaitForSingleObject(event, 0);
    for (U i = 0; i < 300 && !done(&b); ++i) WaitForSingleObject(event, 10);
    CHECK(13, done(&b)); // the other output went on
    CHECK(14, !waveOutRestart(one));
    for (U i = 0; i < 300 && !finished; ++i) Sleep(10);
    CHECK(15, finished == 1 && done(&a));
    CHECK(16, !waveOutGetPosition(one, &now, sizeof now) && now.value == FRAMES);
    CHECK(17, !waveOutWrite(one, &a, sizeof a) && !waveOutReset(one) && finished == 2 && done(&a));
    CHECK(18, !waveOutUnprepareHeader(one, &a, sizeof a) && !waveOutClose(one) && closed == 1 && waveOutClose(one) == 5);
    CHECK(19, !waveOutClose(two));
    ExitProcess(0);
}
