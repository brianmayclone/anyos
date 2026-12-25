// SPDX-License-Identifier: MIT
// Drawing on a graphics object of gdiplus_types.h.
#pragma once
#include "objects.h"
#include "../gdiplus_types.h"

int gp_usable(const Graphics *g); // a status, BUSY while a DC is lent
Matrix gp_to_device(const Graphics *g);
float gp_unit_scale(const Graphics *g, int unit); // device units in one `unit`
Span gp_target_span(const Graphics *g);
// The clip as a mask for `area`, which shrinks to what can be visible. No
// mask stands for a clip that covers all of it. The caller frees the mask.
int gp_clip_mask(const Graphics *g, Span *area, u8 **mask);
// Blends one row, `coverage` counts from 0 to 255.
typedef u32 (*ColorFn)(const void *source, int x, int y);
int gp_draw_shape(Graphics *g, const Path *device, ColorFn color, const void *source);
int gp_fill_path(Graphics *g, const Path *path, const Brush *brush);
int gp_draw_path(Graphics *g, const Path *path, const Pen *pen);
u32 gp_over(u32 front, u32 back, int quality);
// Device access of gdiplus.c: 0 if the window behind it is gone.
int gp_begin_draw(Graphics *g);

// Exported functions that other files here use.
int WIN(GdipCloneImage, 8) GdipCloneImage(const Bitmap *b, Bitmap **out);
int WIN(GdipCreateBitmapFromScan0, 24) GdipCreateBitmapFromScan0(int w, int h, int stride, int format, u32 *bits, Bitmap **out);
int WIN(GdipDeleteGraphics, 4) GdipDeleteGraphics(Graphics *g);
int WIN(GdipDisposeImage, 4) GdipDisposeImage(Bitmap *b);
int WIN(GdipDrawImageI, 16) GdipDrawImageI(Graphics *g, const Bitmap *b, int x, int y);
int WIN(GdipDrawImageRectI, 24) GdipDrawImageRectI(Graphics *g, const Bitmap *b, int x, int y, int w, int h);
int WIN(GdipGetDpiX, 8) GdipGetDpiX(const Graphics *g, float *out);
int WIN(GdipGetDpiY, 8) GdipGetDpiY(const Graphics *g, float *out);
int WIN(GdipGetImageGraphicsContext, 8) GdipGetImageGraphicsContext(Bitmap *b, Graphics **out);
int WIN(GdipLoadImageFromFile, 8) GdipLoadImageFromFile(const u16 *name, Bitmap **out);
int WIN(GdipLoadImageFromStream, 8) GdipLoadImageFromStream(void *stream, Bitmap **out);
int WIN(GdipSaveGraphics, 8) GdipSaveGraphics(Graphics *g, unsigned *id);
int WIN(GdipRestoreGraphics, 8) GdipRestoreGraphics(Graphics *g, unsigned id);
int WIN(GdipGetVisibleClipBounds, 8) GdipGetVisibleClipBounds(const Graphics *g, RectF *out);
int WIN(GdipSetClipRegion, 12) GdipSetClipRegion(Graphics *g, const Region *region, int mode);
