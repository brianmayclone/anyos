// SPDX-License-Identifier: MIT
// uxtheme.dll: painting into a buffer that is copied to the target in one step.
// The buffer uses the coordinates of the target. Shared by PE32 and PE32+.
#include "dispatcher.h"
#ifdef _M_IX86
#define API __stdcall
void __stdcall AcquireSRWLockExclusive(void *);
void __stdcall ReleaseSRWLockExclusive(void *);
#else
#define API
typedef uint8_t u8;
DISPATCH_IMPORT void AcquireSRWLockExclusive(void *);
DISPATCH_IMPORT void ReleaseSRWLockExclusive(void *);
#endif
void *malloc(size_t);
void free(void *);
typedef uintptr_t Gdi;
typedef struct { int left, top, right, bottom; } Rect;
Gdi API CreateCompatibleDC(Gdi);
Gdi API CreateDIBSection(Gdi, const void *, u32, void **, Gdi, u32);
Gdi API SelectObject(Gdi, Gdi);
int API DeleteObject(Gdi);
int API DeleteDC(Gdi);
int API SetWindowOrgEx(Gdi, int, int, void *);
int API BitBlt(Gdi, int, int, int, int, Gdi, int, int, u32);
int API AlphaBlend(Gdi, int, int, int, int, Gdi, int, int, int, int, u32);

enum { COMPATIBLE, BOTTOM_UP, TOP_DOWN, MONOCHROME };
enum { INVALID_ARGUMENT = 0x80070057u, FAILED = 0x80004005u, COPY = 0xcc0020 };
typedef struct {
    u32 size, flags;
    const Rect *exclude;
    const u32 *blend; // a BLENDFUNCTION
} PaintParams;
typedef struct Buffer {
    struct Buffer *next;
    Gdi target, dc, bitmap, before;
    Rect box, exclude;
    u32 format, blend, stride; // stride in bytes
    int blended;
    u8 *bits;
} Buffer;

static Buffer *buffers;
static uintptr_t lock;

static Buffer *find(const Buffer *handle, int take) {
    Buffer *found = NULL;
    AcquireSRWLockExclusive(&lock);
    for (Buffer **at = &buffers; *at; at = &(*at)->next)
        if (*at == handle) {
            found = *at;
            if (take) *at = found->next;
            break;
        }
    ReleaseSRWLockExclusive(&lock);
    return found;
}
static int width(const Buffer *b) { return b->box.right - b->box.left; }
static int height(const Buffer *b) { return b->box.bottom - b->box.top; }
static void release(Buffer *b) {
    if (b->before) SelectObject(b->dc, b->before);
    if (b->bitmap) DeleteObject(b->bitmap);
    if (b->dc) DeleteDC(b->dc);
    free(b);
}
static int allocate(Buffer *b) {
    struct {
        u32 size;
        int width, height;
        uint16_t planes, bits;
        u32 rest[6], colors[2];
    } info = {40, width(b), b->format == BOTTOM_UP ? height(b) : -height(b), 1, b->format == MONOCHROME ? 1 : 32,
              {0}, {0, 0xffffff}};
    b->stride = b->format == MONOCHROME ? ((u32)width(b) + 31) / 32 * 4 : (u32)width(b) * 4;
    b->dc = CreateCompatibleDC(b->target);
    if (b->dc) b->bitmap = CreateDIBSection(b->target, &info, 0, (void **)&b->bits, 0, 0);
    if (b->bitmap && b->bits) b->before = SelectObject(b->dc, b->bitmap);
    return b->before && SetWindowOrgEx(b->dc, b->box.left, b->box.top, NULL);
}

u32 WIN(BufferedPaintInit, 0) BufferedPaintInit(void) { return 0; } // Nothing is kept between two paintings.
u32 WIN(BufferedPaintUnInit, 0) BufferedPaintUnInit(void) { return 0; }

WIN(BeginBufferedPaint, 20) Buffer *BeginBufferedPaint(Gdi target, const Rect *box, u32 format, const PaintParams *params, Gdi *dc) {
    if (dc) *dc = 0;
    if (!target || !box || !dc || format > MONOCHROME || (params && params->size != sizeof *params) ||
        box->right <= box->left || box->bottom <= box->top || (int64_t)box->right - box->left > 32767 ||
        (int64_t)box->bottom - box->top > 32767) {
        SetLastError(87);
        return NULL;
    }
    Buffer *b = malloc(sizeof *b);
    if (!b) {
        SetLastError(8);
        return NULL;
    }
    *b = (Buffer){.target = target, .box = *box, .format = format};
    if (params && params->exclude) b->exclude = *params->exclude;
    if (params && params->blend) b->blend = *params->blend, b->blended = 1;
    if (!allocate(b)) {
        release(b);
        SetLastError(8);
        return NULL;
    }
    // Every buffer starts empty, not only with BPPF_ERASE.
    for (size_t i = 0; i < (size_t)b->stride * height(b); i += 4) *(u32 *)(b->bits + i) = 0;
    AcquireSRWLockExclusive(&lock);
    b->next = buffers;
    buffers = b;
    ReleaseSRWLockExclusive(&lock);
    *dc = b->dc;
    return b;
}

static int show(const Buffer *b, int left, int top, int right, int bottom) {
    const int w = right - left, h = bottom - top;
    if (w <= 0 || h <= 0) return 1;
    return b->blended ? AlphaBlend(b->target, left, top, w, h, b->dc, left, top, w, h, b->blend)
                      : BitBlt(b->target, left, top, w, h, b->dc, left, top, COPY);
}
u32 WIN(EndBufferedPaint, 8) EndBufferedPaint(Buffer *handle, int update) {
    Buffer *b = find(handle, 1);
    if (!b) return INVALID_ARGUMENT;
    int done = 1;
    if (update) {
        // The strips above, left, right and below the part to leave out.
        const Rect r = b->box;
        Rect hole = b->exclude;
        if (hole.left < r.left) hole.left = r.left;
        if (hole.top < r.top) hole.top = r.top;
        if (hole.right > r.right) hole.right = r.right;
        if (hole.bottom > r.bottom) hole.bottom = r.bottom;
        if (hole.left >= hole.right || hole.top >= hole.bottom) done = show(b, r.left, r.top, r.right, r.bottom);
        else
            done = show(b, r.left, r.top, r.right, hole.top) & show(b, r.left, hole.top, hole.left, hole.bottom) &
                   show(b, hole.right, hole.top, r.right, hole.bottom) & show(b, r.left, hole.bottom, r.right, r.bottom);
    }
    release(b);
    return done ? 0 : FAILED;
}

// The part of the buffer inside `box`, from its upper left corner.
static Rect part(const Buffer *b, const Rect *box) {
    Rect r = {0, 0, width(b), height(b)};
    if (!box) return r;
    if (box->left > b->box.left) r.left = box->left < b->box.right ? box->left - b->box.left : r.right;
    if (box->top > b->box.top) r.top = box->top < b->box.bottom ? box->top - b->box.top : r.bottom;
    if (box->right < b->box.right) r.right = box->right > b->box.left ? box->right - b->box.left : 0;
    if (box->bottom < b->box.bottom) r.bottom = box->bottom > b->box.top ? box->bottom - b->box.top : 0;
    return r;
}
static void combine(const Buffer *b, const Rect *box, u32 keep, u32 set) {
    const Rect r = part(b, box);
    for (int y = r.top; y < r.bottom; ++y) {
        u8 *row = b->bits + (size_t)(b->format == BOTTOM_UP ? height(b) - 1 - y : y) * b->stride;
        for (int x = r.left; x < r.right; ++x)
            if (b->format == MONOCHROME) row[x / 8] &= (u8)~(0x80 >> x % 8);
            else ((u32 *)row)[x] = (((u32 *)row)[x] & keep) | set;
    }
}
u32 WIN(BufferedPaintClear, 8) BufferedPaintClear(Buffer *handle, const Rect *box) {
    const Buffer *b = find(handle, 0);
    if (!b) return INVALID_ARGUMENT;
    combine(b, box, 0, 0);
    return 0;
}
u32 WIN(BufferedPaintSetAlpha, 12) BufferedPaintSetAlpha(Buffer *handle, const Rect *box, u32 alpha) {
    const Buffer *b = find(handle, 0);
    if (!b || b->format == MONOCHROME) return INVALID_ARGUMENT;
    combine(b, box, 0xffffff, alpha << 24);
    return 0;
}

u32 WIN(GetBufferedPaintBits, 12) GetBufferedPaintBits(Buffer *handle, void **bits, int *row) {
    const Buffer *b = find(handle, 0);
    const int valid = b && b->format != COMPATIBLE; // Only the other formats have a known layout.
    if (bits) *bits = valid ? b->bits : NULL;
    if (row) *row = !valid ? 0 : b->format == MONOCHROME ? (int)b->stride * 8 : (int)b->stride / 4;
    return !bits || !row || !b ? INVALID_ARGUMENT : valid ? 0 : FAILED;
}
Gdi WIN(GetBufferedPaintDC, 4) GetBufferedPaintDC(Buffer *handle) {
    const Buffer *b = find(handle, 0);
    return b ? b->dc : 0;
}
Gdi WIN(GetBufferedPaintTargetDC, 4) GetBufferedPaintTargetDC(Buffer *handle) {
    const Buffer *b = find(handle, 0);
    return b ? b->target : 0;
}
u32 WIN(GetBufferedPaintTargetRect, 8) GetBufferedPaintTargetRect(Buffer *handle, Rect *out) {
    const Buffer *b = find(handle, 0);
    if (!out) return 0x80004003;
    *out = b ? b->box : (Rect){0};
    return b ? 0 : INVALID_ARGUMENT;
}

// Animations between two pictures do not exist. A program that gets no buffer
// paints its final state directly, as the documentation shows.
uintptr_t WIN(BeginBufferedAnimation, 32) BeginBufferedAnimation(uintptr_t window, Gdi target, const Rect *box, u32 format,
                                                                 const PaintParams *params, const void *animation, Gdi *from, Gdi *to) {
    (void)window, (void)target, (void)box, (void)format, (void)params, (void)animation;
    if (from) *from = 0;
    if (to) *to = 0;
    SetLastError(50);
    return 0;
}
u32 WIN(EndBufferedAnimation, 8) EndBufferedAnimation(uintptr_t handle, int update) {
    (void)handle, (void)update;
    return INVALID_ARGUMENT;
}
int WIN(BufferedPaintRenderAnimation, 8) BufferedPaintRenderAnimation(uintptr_t window, Gdi target) {
    (void)window, (void)target;
    return 0;
}
u32 WIN(BufferedPaintStopAllAnimations, 4) BufferedPaintStopAllAnimations(uintptr_t window) {
    (void)window;
    return 0;
}
