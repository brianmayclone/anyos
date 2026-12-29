// SPDX-License-Identifier: MIT
// Install a single-face TrueType test font at C:\testfont.ttf on a fresh guest.
#include <stdint.h>
typedef unsigned short W;
typedef uintptr_t Handle;
#define API __declspec(dllimport) __stdcall
Handle API CreateFileW(const W *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
int API ReadFile(Handle, void *, unsigned, unsigned *, void *);
int API CloseHandle(Handle);
void API ExitProcess(unsigned);
int API AddFontResourceExW(const W *, unsigned, void *);
int API RemoveFontResourceExW(const W *, unsigned, void *);

static const W path[] = L"C:\\testfont.ttf";

static unsigned probe(void) {
    Handle f = CreateFileW(path, 0x80000000u, 1, 0, 3, 0, 0);
    if (f == UINTPTR_MAX) return 1;
    unsigned char header[4];
    unsigned n = 0;
    int ok = ReadFile(f, header, sizeof header, &n, 0);
    if (!CloseHandle(f) || !ok || n != 4) return 2;
    if (header[0] || header[1] != 1 || header[2] || header[3]) return 3;
    const unsigned flags = 0x10; // FR_PRIVATE
    if (AddFontResourceExW(L"C:\\missing-font.ttf", flags, 0)) return 4;
    if (RemoveFontResourceExW(path, flags, 0)) return 9;
    int added = AddFontResourceExW(path, flags, 0);
    if (!added) return 5;
    if (added != 1) return 6;
    if (!RemoveFontResourceExW(path, flags, 0)) return 7;
    if (RemoveFontResourceExW(path, flags, 0)) return 8;
    return 0;
}

void mainCRTStartup(void) { ExitProcess(probe()); }
