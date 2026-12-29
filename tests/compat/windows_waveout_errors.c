// SPDX-License-Identifier: MIT
// No audio device required. Check both WinMM lookups even when one fails.
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
uintptr_t API LoadLibraryW(const unsigned short *);
uintptr_t API GetProcAddress(uintptr_t, const char *);
unsigned API GetLastError(void);
void API SetLastError(unsigned);
void API ExitProcess(unsigned);
typedef unsigned (__stdcall *ErrorText)(unsigned, void *, unsigned);

static unsigned check(uintptr_t dll, int wide) {
    SetLastError(701);
    ErrorText text = (ErrorText)GetProcAddress(dll, wide ? "waveOutGetErrorTextW" : "waveOutGetErrorTextA");
    if (!text) return GetLastError() == 127 ? 1 : 4;
    // MMSYSERR_BADDEVICEID. Capacity counts characters, including the NUL.
    unsigned short storage[257];
    for (unsigned i = 0; i < 257; ++i) storage[i] = 0xaaaa;
    if (text(2, storage, 256)) return 16;
    unsigned char *bytes = (unsigned char *)storage;
    if (storage[wide ? 256 : 128] != 0xaaaa) return 64;
    for (unsigned i = 0; i < 256; ++i)
        if (!(wide ? storage[i] : bytes[i])) return i ? 0 : 64;
    return 64;
}

void mainCRTStartup(void) {
    uintptr_t dll = LoadLibraryW(L"winmm.dll");
    if (!dll) ExitProcess(256);
    if (!GetProcAddress(dll, "waveOutGetNumDevs") ||
        !GetProcAddress(dll, "waveOutGetDevCapsW") ||
        !GetProcAddress(dll, "waveOutGetDevCapsA")) ExitProcess(257);
    unsigned ansi = check(dll, 0);
    unsigned wide = check(dll, 1);
    ExitProcess(ansi | (wide << 1));
}
