// SPDX-License-Identifier: MIT
// HDROP is a global block: DROPFILES, then names with a double terminator.
void *__stdcall GlobalLock(void *);
int __stdcall GlobalUnlock(void *);
void *__stdcall GlobalFree(void *);
size_t __stdcall GlobalSize(void *);
#ifdef _M_IX86
#define DROP_IMPORT
#else
#define DROP_IMPORT __declspec(dllimport)
#endif
DROP_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
typedef struct { u32 files; int x, y, outside, wide; } DropFiles;
_Static_assert(sizeof(DropFiles) == 20, "DROPFILES");
static u32 drop_query(void *drop, u32 index, u16 *wide, char *ansi, u32 cap) {
    const DropFiles *d = GlobalLock(drop);
    size_t size = d ? GlobalSize(drop) : 0;
    u32 result = 0, count = 0;
    if (size >= sizeof *d && d->files >= sizeof *d && d->files < size) {
        u32 unit = d->wide ? 2 : 1, left = (u32)((size - d->files) / unit);
        const char *p = (const char *)d + d->files;
        for (;; ++count) {
            u32 n = 0;
            while (n < left && (d->wide ? ((const u16 *)p)[n] : (u16)(uint8_t)p[n])) ++n;
            if (!n || n == left) break;
            if (count == index) {
                int in = (int)n;
                if (d->wide && !ansi) {
                    result = n;
                    if (wide && cap) {
                        result = n < cap ? n : cap - 1;
                        __builtin_memcpy(wide, p, result * 2);
                        wide[result] = 0;
                    }
                } else if (!d->wide && !ansi) {
                    result = (u32)MultiByteToWideChar(0, 0, p, in, wide, wide && cap ? (int)cap - 1 : 0);
                    if (wide && cap) wide[result] = 0;
                } else if (d->wide) {
                    result = (u32)WideCharToMultiByte(0, 0, (const u16 *)p, in, cap ? ansi : NULL, cap ? (int)cap - 1 : 0, NULL, NULL);
                    if (cap) ansi[result] = 0;
                } else {
                    result = n < cap ? n : cap ? cap - 1 : n;
                    if (cap) {
                        __builtin_memcpy(ansi, p, result);
                        ansi[result] = 0;
                    }
                }
                break;
            }
            p += (n + 1) * unit;
            left -= n + 1;
        }
        if (index == UINT32_MAX) result = count;
    }
    if (d) GlobalUnlock(drop);
    return result;
}
u32 WIN(DragQueryFileW, 16) DragQueryFileW(void *drop, u32 index, u16 *out, u32 cap) { return drop_query(drop, index, out, NULL, cap); }
u32 WIN(DragQueryFileA, 16) DragQueryFileA(void *drop, u32 index, char *out, u32 cap) {
    char none;
    return drop_query(drop, index, NULL, out ? out : &none, out ? cap : 0);
}
int WIN(DragQueryPoint, 8) DragQueryPoint(void *drop, int *point) {
    const DropFiles *d = GlobalLock(drop);
    int inside = 0;
    if (d && point) {
        point[0] = d->x, point[1] = d->y;
        inside = !d->outside;
    }
    if (d) GlobalUnlock(drop);
    return inside;
}
void WIN(DragFinish, 4) DragFinish(void *drop) { GlobalFree(drop); }
