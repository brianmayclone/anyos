// SPDX-License-Identifier: MIT
// PE32+: curves, filled regions, text fitted into a width and small drawing state.
#include "calls64.h"

enum { STEPS = 16 }; // lines for one curve
int SelectClipRgn(Handle, Handle);
int GetClipRgn(Handle, Handle);
int OffsetRgn(Handle, int, int);
int CombineRgn(Handle, Handle, Handle, int);
u32 GetRegionData(Handle, u32, void *);
Handle CreateRectRgn(int, int, int, int);
int DeleteObject(Handle);
int FillRect(Handle, const Rect *, Handle);
Handle GetCurrentObject(Handle, u32);
int Polyline(Handle, const Point *, int);
int MoveToEx(Handle, int, int, Point *);
int GetViewportOrgEx(Handle, Point *);
int SetViewportOrgEx(Handle, int, int, Point *);
int GetTextExtentPoint32W(Handle, const u16 *, int, Point *);

static int position(Handle dc, Point *at) { return MoveToEx(dc, 0, 0, at) && MoveToEx(dc, at->x, at->y, 0); }
static int rounded(double v) { return (int)(v < 0 ? v - .5 : v + .5); }
static int curves(Handle dc, Point from, const Point *p, u32 parts) {
    if (!parts || parts > 65536) return fail_with(87);
    Point *line = malloc(((size_t)parts * STEPS + 1) * sizeof *line);
    if (!line) return fail_with(8);
    int n = 0;
    line[n++] = from;
    for (u32 i = 0; i < parts; ++i, p += 3) {
        for (int k = 1; k <= STEPS; ++k) {
            double t = (double)k / STEPS, s = 1 - t, a = s * s * s, b = 3 * s * s * t, c = 3 * s * t * t, d = t * t * t;
            line[n++] = (Point){rounded(a * from.x + b * p[0].x + c * p[1].x + d * p[2].x),
                                rounded(a * from.y + b * p[0].y + c * p[1].y + d * p[2].y)};
        }
        from = p[2];
    }
    int ok = Polyline(dc, line, n);
    free(line);
    return ok;
}
EXPORT int PolyBezier(Handle dc, const Point *p, u32 count) {
    if (!p || count < 4 || count % 3 != 1) return fail_with(87);
    return curves(dc, p[0], p + 1, count / 3);
}
EXPORT int PolyBezierTo(Handle dc, const Point *p, u32 count) {
    Point at;
    if (!p || count < 3 || count % 3) return fail_with(87);
    return position(dc, &at) && curves(dc, at, p, count / 3) && MoveToEx(dc, p[count - 1].x, p[count - 1].y, 0);
}
EXPORT int PolylineTo(Handle dc, const Point *p, u32 count) {
    Point at;
    if (!p || !count || count > 1u << 20) return fail_with(87);
    if (!position(dc, &at)) return 0;
    Point *line = malloc(((size_t)count + 1) * sizeof *line);
    if (!line) return fail_with(8);
    line[0] = at;
    for (u32 i = 0; i < count; ++i) line[i + 1] = p[i];
    int ok = Polyline(dc, line, (int)count + 1) && MoveToEx(dc, p[count - 1].x, p[count - 1].y, 0);
    free(line);
    return ok;
}
// The clip of a device context is one rectangle, so a region is filled piece by piece.
EXPORT int FillRgn(Handle dc, Handle region, Handle brush) {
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
EXPORT int PaintRgn(Handle dc, Handle region) { return FillRgn(dc, region, GetCurrentObject(dc, 2)); }
EXPORT int OffsetClipRgn(Handle dc, int dx, int dy) {
    Handle clip = CreateRectRgn(0, 0, 0, 0);
    int kind = 0, found = clip ? GetClipRgn(dc, clip) : -1;
    if (found > 0 && OffsetRgn(clip, dx, dy)) kind = SelectClipRgn(dc, clip);
    else if (!found) kind = 2; // no clip to move
    if (clip) DeleteObject(clip);
    return kind;
}
EXPORT int SetMetaRgn(Handle dc) { return GetCurrentObject(dc, 1) ? 2 : 0; } // the clip already bounds later ones
EXPORT int OffsetViewportOrgEx(Handle dc, int dx, int dy, Point *old) {
    Point at;
    if (!GetViewportOrgEx(dc, &at) || __builtin_add_overflow(at.x, dx, &at.x) || __builtin_add_overflow(at.y, dy, &at.y)) return 0;
    return SetViewportOrgEx(dc, at.x, at.y, old);
}
EXPORT int LineDDA(int x, int y, int x2, int y2, void (*each)(int, int, intptr_t), intptr_t data) {
    int dx = x2 > x ? x2 - x : x - x2, dy = y2 > y ? y2 - y : y - y2, sx = x2 > x ? 1 : -1, sy = y2 > y ? 1 : -1, error = dx - dy;
    if (!each) return fail_with(87);
    while (x != x2 || y != y2) { // the end is not part of the line
        each(x, y, data);
        int twice = 2 * error;
        if (twice > -dy) error -= dy, x += sx;
        if (twice < dx) error += dx, y += sy;
    }
    return 1;
}
EXPORT int GetArcDirection(Handle dc) { return GetCurrentObject(dc, 1) ? 1 : 0; } // AD_COUNTERCLOCKWISE
EXPORT int GetAspectRatioFilterEx(Handle dc, Point *out) {
    if (!out || !GetCurrentObject(dc, 1)) return fail_with(87);
    *out = (Point){0, 0};
    return 1;
}
EXPORT int GetTextCharacterExtra(Handle dc) { return GetCurrentObject(dc, 1) ? 0 : (int)0x80000000; }
EXPORT int SetTextCharacterExtra(Handle dc, int extra) {
    if (!GetCurrentObject(dc, 1)) return (int)0x80000000;
    return extra ? fail_with(50), (int)0x80000000 : 0; // only the spacing of the font
}
EXPORT int SetTextJustification(Handle dc, int extra, int breaks) {
    if (!GetCurrentObject(dc, 1)) return fail_with(6);
    return !extra || !breaks || fail_with(50);
}
EXPORT int GetTextExtentExPointW(Handle dc, const u16 *s, int count, int most, int *fit, int *extents, Point *size) {
    if ((!s && count) || count < 0 || !size) return fail_with(87);
    int inside = 0;
    for (int i = 1; i <= count && (fit || extents); ++i) {
        Point p;
        if (!GetTextExtentPoint32W(dc, s, i, &p)) return 0;
        if (fit && p.x > most) break;
        if (extents) extents[i - 1] = p.x;
        inside = i;
    }
    if (fit) *fit = inside;
    return GetTextExtentPoint32W(dc, s ? s : (const u16 *)L"", count, size);
}
// RGNDATA: a header of 32 bytes, then rectangles.
EXPORT Handle ExtCreateRegion(const float *matrix, u32 bytes, const u32 *data) {
    static const float same[6] = {1, 0, 0, 1, 0, 0};
    const Rect *r = (const Rect *)(const void *)(data + 8);
    if (!data || bytes < 32 || data[0] != 32 || data[1] != 1 || data[2] > (bytes - 32) / 16) return fail_with(87), (Handle)0;
    for (int i = 0; matrix && i < 6; ++i)
        if ((i == 1 || i == 2) && matrix[i] != same[i]) return fail_with(50), (Handle)0; // moved and scaled, not turned
    Handle all = CreateRectRgn(0, 0, 0, 0);
    for (u32 i = 0; i < data[2] && all; ++i) {
        Rect at = r[i];
        if (matrix) {
            at.left = rounded(at.left * (double)matrix[0] + matrix[4]), at.right = rounded(at.right * (double)matrix[0] + matrix[4]);
            at.top = rounded(at.top * (double)matrix[3] + matrix[5]), at.bottom = rounded(at.bottom * (double)matrix[3] + matrix[5]);
        }
        Handle one = CreateRectRgn(at.left, at.top, at.right, at.bottom);
        int ok = one && CombineRgn(all, all, one, 2); // RGN_OR
        if (one) DeleteObject(one);
        if (!ok) DeleteObject(all), all = 0;
    }
    return all;
}
