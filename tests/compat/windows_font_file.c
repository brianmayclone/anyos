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
API const W *GetCommandLineW(void);
Handle API CreateCompatibleDC(Handle);
Handle API CreateFontW(int, int, int, int, int, unsigned, unsigned, unsigned, unsigned, unsigned,
                       unsigned, unsigned, unsigned, const W *);
Handle API SelectObject(Handle, Handle);
unsigned API GetFontData(Handle, unsigned, unsigned, void *, unsigned);
int API DeleteObject(Handle);
int API DeleteDC(Handle);
int API AddFontResourceExW(const W *, unsigned, void *);
int API RemoveFontResourceExW(const W *, unsigned, void *);

static const W path[] = L"C:\\testfont.ttf";

// Pass a non-installed family as the remainder of the command line.
static const W *family(void) {
    const W *s = GetCommandLineW();
    if (*s == '"') {
        ++s;
        while (*s && *s != '"') ++s;
        if (*s) ++s;
    }
    while (*s && *s != ' ') ++s;
    while (*s == ' ') ++s;
    return s;
}

static int selected_file(Handle dc) {
    static unsigned char data[4096], copy[4097];
    Handle f = CreateFileW(path, 0x80000000u, 1, 0, 3, 0, 0);
    if (f == UINTPTR_MAX) return 0;
    unsigned size = GetFontData(dc, 0, 0, 0, 0), offset = 0, n;
    int ok = 0;
    while (ReadFile(f, data, sizeof data, &n, 0)) {
        if (!n) {
            ok = offset && offset == size;
            break;
        }
        copy[n] = 0xaa;
        if (GetFontData(dc, 0, offset, copy, n) != n || copy[n] != 0xaa) break;
        for (unsigned j = 0; j < n; ++j)
            if (data[j] != copy[j]) goto done;
        offset += n;
    }
done:
    CloseHandle(f);
    return ok;
}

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
    const W *name = family();
    if (!*name) return 18;
    Handle dc = CreateCompatibleDC(0);
    Handle font = CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, name);
    if (!dc || !font) return 10;
    Handle previous = SelectObject(dc, font);
    if (!previous || previous == UINTPTR_MAX) return 11;
    unsigned before = GetFontData(dc, 0, 0, 0, 0);
    if (SelectObject(dc, previous) != font || !DeleteObject(font)) return 19;
#ifdef _WIN64
    if (AddFontResourceExW(path, 0, 0) || AddFontResourceExW(path, flags | 1, 0)) return 20;
#endif
    int added = AddFontResourceExW(path, flags, 0);
    if (!added) return 5;
    if (added != 1) return 6;
#ifdef _WIN64
    if (RemoveFontResourceExW(path, flags | 0x20, 0)) return 21;
#endif
    font = CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, name);
    if (!font || SelectObject(dc, font) != previous) return 22;
    if (GetFontData(dc, 0, 0, 0, 0) == before) return 23;
    if (!selected_file(dc)) return 12;
    unsigned char magic[5] = {0, 0, 0, 0, 0xaa};
    if (GetFontData(dc, 0x64616568, 12, magic, 4) != 4 ||
        magic[0] != 0x5f || magic[1] != 0x0f || magic[2] != 0x3c ||
        magic[3] != 0xf5 || magic[4] != 0xaa) return 13;
    if (GetFontData(dc, 0x64616568, UINT32_MAX, magic, 1) != UINT32_MAX) return 24;
#ifdef _WIN64
    if (GetFontData(dc, 0, 0, magic, 0) || magic[0] != 0x5f) return 25;
#endif
    if (GetFontData(dc, 0x11223344, 0, magic, 1) != UINT32_MAX) return 14;
    if (SelectObject(dc, previous) != font || !DeleteObject(font)) return 15;
    if (!RemoveFontResourceExW(path, flags, 0)) return 7;
    font = CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, name);
    if (!font || SelectObject(dc, font) != previous || GetFontData(dc, 0, 0, 0, 0) != before) return 16;
    if (SelectObject(dc, previous) != font || !DeleteObject(font) || !DeleteDC(dc)) return 17;
    if (RemoveFontResourceExW(path, flags, 0)) return 8;
    return 0;
}

void mainCRTStartup(void) { ExitProcess(probe()); }
