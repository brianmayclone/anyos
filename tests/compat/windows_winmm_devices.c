// SPDX-License-Identifier: MIT
// Direct PE32+ imports exercise WinMM forwarding and device enumeration.
// With no legacy joystick or recording device, failure must preserve the caller's data.
#include <stdint.h>
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport)
API __declspec(noreturn) void ExitProcess(U);
API void OutputDebugStringA(const char *);
#define CHECK(condition) do { if (!(condition)) ExitProcess(__LINE__); } while (0)

#ifdef JOYSTICK
API U joyGetNumDevs(void);
API U joyGetDevCapsA(H, void *, U);
API U joyGetDevCapsW(H, void *, U);
API U joyGetPos(U, void *);
API U joyGetPosEx(U, void *);
#else
API U waveInGetNumDevs(void);
API U waveInGetDevCapsA(H, void *, U);
API U waveInGetDevCapsW(H, void *, U);
API U waveInGetPosition(H, void *, U);
API U waveInMessage(H, U, H, H);
#endif

void mainCRTStartup(void) {
    U data[184];
    for (U i = 0; i < 184; ++i) data[i] = 0xabcdef00 + i;
#ifdef JOYSTICK
    enum { INVALID_PARAM = 11, PARMS = 165, UNPLUGGED = 167 };
    CHECK(joyGetNumDevs() == 16);
    CHECK(joyGetDevCapsA(0, data, 404) == PARMS);
    CHECK(joyGetDevCapsW(15, data, 728) == PARMS);
    CHECK(joyGetPos(0, data) == UNPLUGGED);
    CHECK(joyGetPos(16, data) == PARMS);
    CHECK(joyGetPos(0, 0) == PARMS);
    U state[13] = {52, 255};
    CHECK(joyGetPosEx(15, state) == UNPLUGGED);
    CHECK(joyGetPosEx(16, state) == PARMS);
    CHECK(joyGetPosEx(0, 0) == PARMS);
    CHECK(state[0] == 52 && state[1] == 255);
    state[0] = 0;
    CHECK(joyGetPosEx(0, state) == INVALID_PARAM && state[0] == 0);
    state[0] = 48;
    CHECK(joyGetPosEx(0, state) == INVALID_PARAM && state[0] == 48);
    state[0] = 56;
    CHECK(joyGetPosEx(0, state) == INVALID_PARAM && state[0] == 56);
    CHECK(state[1] == 255);
    for (U i = 2; i < 13; ++i) CHECK(state[i] == 0);
#else
    enum { BAD_DEVICE = 2, BAD_HANDLE = 5 };
    CHECK(waveInGetNumDevs() == 0);
    CHECK(waveInGetDevCapsA(0, data, 48) == BAD_DEVICE);
    CHECK(waveInGetDevCapsW(0, data, 80) == BAD_DEVICE);
    CHECK(waveInGetPosition(0, data, 12) == BAD_HANDLE);
    CHECK(waveInMessage(0, 0, 0, 0) == BAD_HANDLE);
#endif
    for (U i = 0; i < 184; ++i) CHECK(data[i] == 0xabcdef00 + i);
    OutputDebugStringA("WINMM_DEVICE_CHECKS_OK");
    ExitProcess(0);
}
