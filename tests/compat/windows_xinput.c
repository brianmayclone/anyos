// SPDX-License-Identifier: MIT
// Windows applications often load XInput dynamically even without a gamepad.
#include <stdint.h>
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API H LoadLibraryA(const char *);
API H GetProcAddress(H, const char *);
API int FreeLibrary(H);
API void OutputDebugStringA(const char *);
API __declspec(noreturn) void ExitProcess(U);

enum { BAD_ARGUMENTS = 160, NOT_CONNECTED = 1167, EMPTY = 4306 };
typedef U (__stdcall *Read)(U, void *);
typedef U (__stdcall *Write)(U, const void *);
typedef U (__stdcall *Query)(U, U, void *);
typedef U (__stdcall *Audio)(U, void *, void *);
typedef U (__stdcall *Battery)(U, unsigned char, void *);
typedef void (__stdcall *Enable)(int);

#ifdef STATIC_IMPORT
API U XInputGetState(U, void *);
#endif

#ifdef _WIN64
typedef U (*AudioIds)(U, uint16_t *, U *, uint16_t *, U *);
static int ordinals(H module, int modern) {
    static const char *const names[] = {
        "XInputGetState", "XInputSetState", "XInputGetCapabilities", "XInputEnable",
        "XInputGetDSoundAudioDeviceGuids", "XInputGetBatteryInformation", "XInputGetKeystroke"
    };
    for (U i = 0; i < sizeof names / sizeof *names; ++i) {
        const char *name = modern && i == 4 ? "XInputGetAudioDeviceIds" : names[i];
        H number = modern && i == 4 ? 10 : i + 2;
        H address = GetProcAddress(module, (const char *)number);
        if (!address || address != GetProcAddress(module, name)) return 0;
    }
    return 1;
}
#endif

static U check(H module, U version) {
    Read state = (Read)GetProcAddress(module, "XInputGetState");
    Write vibrate = (Write)GetProcAddress(module, "XInputSetState");
    Query caps = (Query)GetProcAddress(module, "XInputGetCapabilities");
    if (!state || !vibrate || !caps) return 2;
    U data[8], motors = 0;
    for (U i = 0; i <= 4; ++i) {
        U expected = i < 4 ? NOT_CONNECTED : BAD_ARGUMENTS;
        if (state(i, data) != expected) return 3;
        if (vibrate(i, &motors) != expected) return 4;
        if (caps(i, 0, data) != expected) return 5;
    }
    int modern = 0;
#ifdef _WIN64
    modern = version == 3; // XInput 1.4
    if ((version == 2 || modern) && !ordinals(module, modern)) return 6;
#endif
    if (version == 2 || modern) {
        Enable enable = (Enable)GetProcAddress(module, "XInputEnable");
        Audio audio = modern ? 0 : (Audio)GetProcAddress(module, "XInputGetDSoundAudioDeviceGuids");
        Battery battery = (Battery)GetProcAddress(module, "XInputGetBatteryInformation");
        Query key = (Query)GetProcAddress(module, "XInputGetKeystroke");
        if (!enable || (!modern && !audio) || !battery || !key) return 6;
        enable(0);
        if (state(0, data) != NOT_CONNECTED || vibrate(0, &motors) != NOT_CONNECTED) return 3;
#ifdef _WIN64
        if (modern) {
            AudioIds ids = (AudioIds)GetProcAddress(module, (const char *)10);
            uint16_t render[16], capture[16];
            U nr = 16, nc = 16;
            if (ids(0, render, &nr, capture, &nc) != NOT_CONNECTED ||
                ids(4, render, &nr, capture, &nc) != BAD_ARGUMENTS) return 7;
        }
#endif
        enable(1);
        for (U i = 0; i <= 4; ++i) {
            U expected = i < 4 ? NOT_CONNECTED : BAD_ARGUMENTS;
            if (!modern && audio(i, data, data + 4) != expected) return 7;
            if (battery(i, 0, data) != expected) return 7;
            if (key(i, 0, data) != expected) return 8;
        }
        if (key(0xff, 0, data) != EMPTY) return 8;
    }
    return 0;
}

void mainCRTStartup(void) {
#ifdef STATIC_IMPORT
    U data[4];
    if (XInputGetState(0, data) != NOT_CONNECTED || XInputGetState(4, data) != BAD_ARGUMENTS)
        ExitProcess(50);
#endif
    static const char *const names[] = {
        "xinput1_1.dll", "xinput1_2.dll", "xinput1_3.dll", "xinput1_4.dll", "xinput9_1_0.dll"
    };
    // Tens identify the DLL (zero based), units identify the failed check.
    for (U i = 0; i < sizeof names / sizeof *names; ++i) {
        H module = LoadLibraryA(names[i]);
        if (!module) ExitProcess(10 * i + 1);
        U result = check(module, i);
        if (result) ExitProcess(10 * i + result);
        if (!FreeLibrary(module)) ExitProcess(10 * i + 9);
    }
    OutputDebugStringA("XINPUT OK\n");
    ExitProcess(0);
}
