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

static unsigned check(ErrorText text, int wide) {
    unsigned short storage[257];
    unsigned char *bytes = (unsigned char *)storage;
    for (unsigned code = 0; code <= 36; ++code) {
        for (unsigned i = 0; i < 257; ++i) storage[i] = 0xaaaa;
        unsigned result = text(code, storage, 256);
        if (storage[wide ? 256 : 128] != 0xaaaa) return 64;
        if ((code > 21 && code < 32) || code == 36) {
            if (result != 9) return 16; // MMSYSERR_BADERRNUM
            continue;
        }
        if (result) return 16;
        unsigned length = 0;
        while (length < 256 && (wide ? storage[length] : bytes[length])) ++length;
        if (!length || length == 256) return 64;
    }
    // A bad device ID must give the same prefix at smaller capacities.
    if (text(2, storage, 256)) return 16;
    unsigned short prefix[3];
    for (unsigned i = 0; i < 3; ++i) {
        prefix[i] = wide ? storage[i] : bytes[i];
        if (!prefix[i]) return 64;
    }
    for (unsigned cap = 0; cap <= 4; ++cap) {
        for (unsigned i = 0; i < 6; ++i) storage[i] = 0xaaaa;
        if (text(2, storage, cap)) return 16;
        for (unsigned i = 0; i < cap; ++i)
            if ((wide ? storage[i] : bytes[i]) != (i + 1 == cap ? 0 : prefix[i])) return 64;
        if (bytes[cap * (wide + 1)] != 0xaa || bytes[cap * (wide + 1) + 1] != 0xaa) return 64;
    }
    return text(UINT32_MAX, storage, 256) == 9 ? 0 : 16;
}

#ifdef DIRECT_IMPORT
unsigned API waveOutGetErrorTextA(unsigned, void *, unsigned);
unsigned API waveOutGetErrorTextW(unsigned, void *, unsigned);

void mainCRTStartup(void) {
    unsigned ansi = check(waveOutGetErrorTextA, 0);
    unsigned wide = check(waveOutGetErrorTextW, 1);
    ExitProcess(ansi | (wide << 1));
}
#else
static unsigned lookup(uintptr_t dll, int wide) {
    SetLastError(701);
    ErrorText text = (ErrorText)GetProcAddress(dll, wide ? "waveOutGetErrorTextW" : "waveOutGetErrorTextA");
    if (!text) return GetLastError() == 127 ? 1 : 4;
    return check(text, wide);
}

void mainCRTStartup(void) {
    uintptr_t dll = LoadLibraryW(L"winmm.dll");
    if (!dll) ExitProcess(256);
    if (!GetProcAddress(dll, "waveOutGetNumDevs") ||
        !GetProcAddress(dll, "waveOutGetDevCapsW") ||
        !GetProcAddress(dll, "waveOutGetDevCapsA")) ExitProcess(257);
    unsigned ansi = lookup(dll, 0);
    unsigned wide = lookup(dll, 1);
    ExitProcess(ansi | (wide << 1));
}
#endif
