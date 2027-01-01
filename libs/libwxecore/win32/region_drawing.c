// SPDX-License-Identifier: MIT
// Round regions, and regions that are filled, framed or moved as a clip, for
// PE32 and PE32+. They only use the public functions of both widths.
#include "dispatcher.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif
typedef uintptr_t Handle;
typedef struct { int left, top, right, bottom; } Rect;
void *malloc(size_t);
void free(void *);
Handle API CreateRectRgn(int, int, int, int);
Handle API CreateRoundRectRgn(int, int, int, int, int, int);
int API CombineRgn(Handle, Handle, Handle, int);
int API OffsetRgn(Handle, int, int);
int API GetRgnBox(Handle, Rect *);
u32 API GetRegionData(Handle, u32, void *);
int API GetClipRgn(Handle, Handle);
int API SelectClipRgn(Handle, Handle);
int API FillRect(Handle, const Rect *, Handle);
Handle API GetCurrentObject(Handle, u32);
int API DeleteObject(Handle);

static int fail_with(u32 error) {
    SetLastError(error);
    return 0;
}

Handle WIN(CreateEllipticRgn, 16) API CreateEllipticRgn(int l, int t, int r, int b) {
    int w = r > l ? r - l : l - r, h = b > t ? b - t : t - b;
    return CreateRoundRectRgn(l, t, r, b, w, h);
}
Handle WIN(CreateEllipticRgnIndirect, 4) API CreateEllipticRgnIndirect(const Rect *r) {
    return r ? CreateEllipticRgn(r->left, r->top, r->right, r->bottom) : (Handle)fail_with(87);
}
// The clip of a device context is one rectangle, so a region is filled piece by piece.
int WIN(FillRgn, 12) API FillRgn(Handle dc, Handle region, Handle brush) {
    u32 bytes = GetRegionData(region, 0, 0);
    if (!brush || !bytes) return fail_with(6);
    u32 *data = malloc(bytes);
    if (!data) return fail_with(8);
    int ok = GetRegionData(region, bytes, data) == bytes;
    const Rect *r = (const Rect *)(const void *)(data + 8); // after the header
    for (u32 i = 0; ok && i < data[2]; ++i) ok = FillRect(dc, &r[i], brush) != 0;
    free(data);
    return ok;
}
int WIN(PaintRgn, 8) API PaintRgn(Handle dc, Handle region) { return FillRgn(dc, region, GetCurrentObject(dc, 2)); }
int WIN(OffsetClipRgn, 12) API OffsetClipRgn(Handle dc, int dx, int dy) {
    Handle clip = CreateRectRgn(0, 0, 0, 0);
    int kind = 0, found = clip ? GetClipRgn(dc, clip) : -1;
    if (found > 0 && OffsetRgn(clip, dx, dy)) kind = SelectClipRgn(dc, clip);
    else if (!found) kind = 2; // no clip to move
    if (clip) DeleteObject(clip);
    return kind;
}
int WIN(FrameRgn, 20) API FrameRgn(Handle dc, Handle region, Handle brush, int w, int h) {
    static const signed char moves[4][2] = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}};
    Rect box;
    if (!brush || w <= 0 || h <= 0 || !GetRgnBox(region, &box)) return fail_with(87);
    Handle inner = CreateRectRgn(0, 0, 0, 0), moved = CreateRectRgn(0, 0, 0, 0);
    int ok = inner && moved && CombineRgn(inner, region, 0, 5); // RGN_COPY
    for (unsigned i = 0; i < 4 && ok; ++i) {
        CombineRgn(moved, region, 0, 5);
        OffsetRgn(moved, moves[i][0] * w, moves[i][1] * h);
        ok = CombineRgn(inner, inner, moved, 1); // RGN_AND
    }
    // The clip has one rectangle, so the frame is filled piece by piece.
    ok = ok && CombineRgn(inner, region, inner, 4) && FillRgn(dc, inner, brush); // RGN_DIFF
    DeleteObject(inner);
    DeleteObject(moved);
    return ok;
}

#ifdef _M_IX86
// PE32+ has these beside its fonts and windows.
typedef struct { int metrics[11]; u16 first, last, other, wrap; uint8_t italic, underlined, struck, family, charset; } Metrics;
int API GetTextMetricsW(Handle, Metrics *);
int API TranslateCharsetInfo(uintptr_t, u32 *, u32);
int API InvalidateRect(Handle, const Rect *, int);
int API ValidateRect(Handle, const Rect *);
enum { DEFAULT_CHARSET = 1, SOURCE_CHARSET = 1 };

int WIN(GetTextCharsetInfo, 12) API GetTextCharsetInfo(Handle dc, u32 *signature, u32 flags) {
    Metrics m;
    if (flags) return fail_with(87), DEFAULT_CHARSET;
    if (!GetTextMetricsW(dc, &m)) return fail_with(6), DEFAULT_CHARSET;
    int charset = m.charset == DEFAULT_CHARSET ? 0 : m.charset;
    if (signature) { // FONTSIGNATURE: no Unicode ranges are told, only the code page
        u32 info[8] = {0};
        TranslateCharsetInfo((uintptr_t)charset, info, SOURCE_CHARSET);
        for (unsigned i = 0; i < 6; ++i) signature[i] = info[i + 2];
    }
    return charset;
}
int WIN(GetTextCharset, 4) API GetTextCharset(Handle dc) { return GetTextCharsetInfo(dc, NULL, 0); }

static int each_part(Handle window, Handle region, int erase, int valid) {
    u32 bytes = GetRegionData(region, 0, NULL);
    u32 *data = bytes ? malloc(bytes) : NULL;
    int ok = data && GetRegionData(region, bytes, data) == bytes;
    const Rect *r = (const Rect *)(const void *)(data + 8); // after the header
    for (u32 i = 0; ok && i < data[2]; ++i) ok = valid ? ValidateRect(window, r + i) : InvalidateRect(window, r + i, erase);
    free(data);
    return ok;
}
int WIN(InvalidateRgn, 12) API InvalidateRgn(Handle window, Handle region, int erase) {
    return region ? each_part(window, region, erase, 0) : InvalidateRect(window, NULL, erase);
}
int WIN(ValidateRgn, 8) API ValidateRgn(Handle window, Handle region) {
    return region ? each_part(window, region, 0, 1) : ValidateRect(window, NULL);
}
#endif
