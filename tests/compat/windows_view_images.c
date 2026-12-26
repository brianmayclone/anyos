// SPDX-License-Identifier: MIT
// usage: PROGRAM DIRECTORY/ ... : maps all DLLs there as images without code
// and compares each byte with the sections of the file.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uint8_t B;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define CALL __stdcall
API H CALL CreateFileW(const W *, U, U, void *, U, U, H);
API int CALL WriteFile(H, const void *, U, U *, void *);
API int CALL ReadFile(H, void *, U, U *, void *);
API U CALL GetFileSize(H, U *);
API int CALL CloseHandle(H);
API H CALL CreateFileMappingW(H, void *, U, U, U, const W *);
API void *CALL MapViewOfFile(H, U, U, U, size_t);
API int CALL UnmapViewOfFile(const void *);
API void *CALL VirtualAlloc(void *, size_t, U, U);
API int CALL VirtualFree(void *, size_t, U);
API H CALL FindFirstFileW(const W *, void *);
API int CALL FindNextFileW(H, void *);
API int CALL FindClose(H);
API const W *CALL GetCommandLineW(void);
API H CALL GetStdHandle(U);
API __declspec(noreturn) void CALL ExitProcess(U);
#define NONE ((H)-1)
static U counts[4]; // equal, large, more in the file than in memory, not an image

static U u32(const B *p) { return p[0] | p[1] << 8 | p[2] << 16 | (U)p[3] << 24; }
static void say(const char *text, U n) {
    char line[80];
    U at = 0, done, digits = 1;
    while (*text) line[at++] = *text++;
    for (U rest = n; rest >= 10; rest /= 10) ++digits;
    for (U i = digits; i--; n /= 10) line[at + i] = (char)('0' + n % 10);
    at += digits;
    line[at++] = '\n';
    WriteFile(GetStdHandle((U)-11), line, at, &done, 0);
}
static int same(const B *image, const B *file, U size) {
    const B *pe = file + u32(file + 60), *sections = pe + 24 + (pe[20] | pe[21] << 8);
    U count = pe[6] | pe[7] << 8, end = u32(pe + 80), headers = u32(pe + 84), at = 0;
    int more = 0;
    for (; at < headers; ++at) if (image[at] != file[at]) return 0;
    for (U i = 0; i < count; ++i, sections += 40) {
        U place = u32(sections + 12), raw = u32(sections + 16), from = raw ? u32(sections + 20) : 0;
        if (raw > size || from > size - raw) return 0;
        more |= raw > u32(sections + 8);
        for (; at < place; ++at) if (image[at]) return 0;
        for (U k = 0; k < raw && at < end; ++k, ++at) if (image[at] != file[from + k]) return 0;
    }
    for (; at < end; ++at) if (image[at]) return 0;
    counts[1] += size >= 256 << 10;
    counts[2] += (U)more;
    return 1;
}
static void check(const W *name) {
    U n;
    H file = CreateFileW(name, 0x80000000, 7, 0, 3, 0, 0);
    if (file == NONE) ExitProcess(3);
    U size = GetFileSize(file, 0);
    H section = size ? CreateFileMappingW(file, 0, 0x11000002, 0, 0, 0) : 0;
    if (!section) {
        ++counts[3];
        CloseHandle(file);
        return;
    }
    B *data = VirtualAlloc(0, size, 0x3000, 4);
    if (!data || !ReadFile(file, data, size, &n, 0) || n != size) ExitProcess(4);
    const B *image = MapViewOfFile(section, 4, 0, 0, 0);
    if (!image) ExitProcess(5);
    if (!same(image, data, size)) {
        U length = 0;
        char plain[300];
        for (; name[length] && length < 299; ++length) plain[length] = (char)name[length];
        WriteFile(GetStdHandle((U)-11), plain, length, &n, 0);
        say(" differs, size ", size);
        ExitProcess(6);
    }
    ++counts[0];
    UnmapViewOfFile(image), CloseHandle(section), CloseHandle(file), VirtualFree(data, 0, 0x8000);
}

void mainCRTStartup(void) {
    static struct { U head[11]; W name[260 + 14 + 32]; } found;
    static W path[600];
    const W *s = GetCommandLineW();
    int quoted = 0;
    for (; *s && (quoted || *s != ' '); ++s) quoted ^= *s == '"';
    while (*s) {
        while (*s == ' ') ++s;
        U length = 0;
        // '+' stands for a blank, so that no shell needs quotes.
        for (; *s && *s != ' '; ++s) path[length++] = *s == '+' ? ' ' : *s;
        if (!length) break;
        for (U i = 0; i < 6; ++i) path[length + i] = (W) "*.dll"[i];
        H search = FindFirstFileW(path, &found);
        if (search == NONE) ExitProcess(2);
        do {
            U i = 0;
            do path[length + i] = found.name[i]; while (found.name[i++]);
            check(path);
        } while (FindNextFileW(search, &found));
        FindClose(search);
    }
    say("images equal: ", counts[0]);
    say("of them 256 KB or more: ", counts[1]);
    say("with sections longer in the file than in memory: ", counts[2]);
    say("not images: ", counts[3]);
    ExitProcess(counts[0] ? 0 : 1);
}
