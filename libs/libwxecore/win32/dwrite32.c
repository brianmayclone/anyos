// SPDX-License-Identifier: MIT
// PE32 DirectWrite: the shared objects without the Direct2D drawing part.
// This unit is built with -mrtd, so every function without a convention of
// its own is __stdcall, as the COM methods and the callbacks of a client are.
#include <stddef.h>
#include <stdint.h>
#include "../graphics_stats.h"

typedef uintptr_t Handle;
typedef uint32_t Hr;
typedef struct { float x, y; } Point;
typedef struct { float l, t, r, b; } Box;
typedef struct { float r, g, b, a; } Color;
typedef struct { uint32_t w, h; } Size;
typedef struct { int32_t l, t, r, b; } Rect;
typedef struct { float a, b, c, d, x, y; } Matrix;
typedef struct { uint32_t a; uint16_t b, c; uint8_t d[8]; } Guid;

#define IMPORT extern
#define DW_NO_GDI
#define DW_NO_TARGET
#define DW_EXPORT __pragma(comment(linker, "/export:DWriteCreateFactory=_DWriteCreateFactory@12"))
Handle GetProcessHeap(void);
void *HeapAlloc(Handle, unsigned, size_t);
int HeapFree(Handle, unsigned, void *);
Handle GetDC(Handle);
unsigned GetDpiForSystem(void);
Handle CreateCompatibleDC(Handle);
Handle CreateCompatibleBitmap(Handle, int, int);
Handle SelectObject(Handle, Handle);
int DeleteObject(Handle);
int DeleteDC(Handle);
Handle CreateFileW(const uint16_t *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
int GetFileSizeEx(Handle, uint64_t *);
int SetFilePointerEx(Handle, int64_t, uint64_t *, unsigned);
int ReadFile(Handle, void *, unsigned, unsigned *, void *);
int CloseHandle(Handle);
extern __cdecl unsigned wxe_call(unsigned, unsigned, unsigned, unsigned, unsigned);
#include "../font_file.h"

static Handle WxeGetSurface(Handle window) {
    return wxe_call(0x118, window, 0, 0, 0);
}
static int wxe_text_request(Handle surface, const uint16_t *text, int count, void *request) {
    return wxe_call(0x152, surface, (unsigned)(uintptr_t)text, count, (unsigned)(uintptr_t)request);
}

enum {
    POINTER = 0x80004003, NO_INTERFACE = 0x80004002, BAD_ARG = 0x80070057, NO_MEMORY = 0x8007000e,
    UNSUPPORTED = 0x88990003, LOST = 0x8899000c, WRONG_STATE = 0x88990001, MAX_EDGE = 8192
};
static float square_root(float x) {
    __asm__("fsqrt" : "+t"(x));
    return x;
}
#define __builtin_sqrtf square_root
static float lower(float a, float b) { return a < b ? a : b; }
static float upper(float a, float b) { return a > b ? a : b; }
static const Guid unknown = {0,0,0,{0xc0,0,0,0,0,0,0,0x46}};
static int same(const Guid *a, const Guid *b) { return !__builtin_memcmp(a, b, sizeof *a); }

typedef const void *const *Table;
typedef struct { Table methods; unsigned refs; void *owner; } Object;
static void *create(void *owner, Table methods, size_t bytes) {
    Object *o = HeapAlloc(GetProcessHeap(), 8, bytes);
    if (o) *o = (Object){methods, 1, owner};
    return o;
}
static unsigned retain(Object *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED); }
static void dw_cleanup(Object *);
static unsigned release(Object *o) {
    unsigned left = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (left) return left;
    dw_cleanup(o);
    HeapFree(GetProcessHeap(), 0, o);
    return 0;
}

#include "../dwrite.h"
