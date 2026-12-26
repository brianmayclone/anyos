// SPDX-License-Identifier: MIT
// Text in the cells of a console for PE32 programs.
#include "runtime.h"
#include "console.h"
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
int __stdcall WriteFile(u32, const void *, u32, u32 *, void *);
void *malloc(size_t);
void free(void *);

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

typedef struct { short size_x, size_y, x, y; u16 attributes; short window[4], largest_x, largest_y; } Screen;
int __stdcall GetConsoleScreenBufferInfo(u32, Screen *);

static u32 decimal(char *p, u32 value) {
    char digits[10];
    u32 n = 0, i = 0;
    do digits[n++] = (char)('0' + value % 10); while (value /= 10);
    while (n) p[i++] = digits[--n];
    return i;
}
// Text at a place, line by line, without moving the cursor of the program.
int WIN(WriteConsoleOutputCharacterW, 20)
WriteConsoleOutputCharacterW(u32 h, const u16 *text, u32 count, u32 at, u32 *written) {
    Screen s;
    if (written) *written = 0;
    if (!GetConsoleScreenBufferInfo(h, &s)) return 0;
    u32 x = at & 0xffff, y = at >> 16, columns = (u32)s.size_x, rows = (u32)s.size_y;
    if (!text || x >= columns || y >= rows) return fail(87);
    u32 room = (rows - y) * columns - x;
    if (count > room) count = room;
    char *out = malloc(count * 3 + (rows - y) * 16 + 8);
    if (!out) return fail(8);
    u32 n = 0;
    out[n++] = 0x1b, out[n++] = '7';
    for (u32 left = count; left; ++y, x = 0) {
        u32 part = columns - x < left ? columns - x : left;
        out[n++] = 0x1b, out[n++] = '[';
        n += decimal(out + n, y + 1);
        out[n++] = ';';
        n += decimal(out + n, x + 1);
        out[n++] = 'H';
        for (u32 i = 0; i < part; ++i) {
            u16 c = text[i] < 32 || text[i] == 127 ? ' ' : text[i];
            n += (u32)WideCharToMultiByte(65001, 0, &c, 1, out + n, 3, NULL, NULL);
        }
        text += part, left -= part;
    }
    out[n++] = 0x1b, out[n++] = '8';
    u32 sent;
    int ok = WriteFile(h, out, n, &sent, NULL) && sent == n;
    free(out);
    if (ok && written) *written = count;
    return ok;
}
int WIN(WriteConsoleOutputCharacterA, 20)
WriteConsoleOutputCharacterA(u32 h, const char *text, u32 count, u32 at, u32 *written) {
    if (written) *written = 0;
    if (!text || count > 0x100000) return fail(87);
    u16 *wide = malloc((count + 1) * sizeof *wide);
    if (!wide) return fail(8);
    int units = count ? MultiByteToWideChar(1, 0, text, (int)count, wide, (int)count) : 0; // CP_OEMCP
    int ok = WriteConsoleOutputCharacterW(h, wide, (u32)units, at, written);
    free(wide);
    return ok;
}
