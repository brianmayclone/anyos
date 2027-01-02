// SPDX-License-Identifier: MIT
// Native unit test for the freestanding raster code with an in-memory display.
#include <stdarg.h>
#include <assert.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#define WXE_HOST_TEST
// The raster fixture calls the color callback using the host C ABI.
#if !defined(_WIN32) && !defined(__stdcall)
#define __stdcall
#endif
#include "../../libs/libwxecore/gdi.c"
#include "../../libs/libwxecore/win32/text_cache.c"

// The host raster fixture has no installed font files or DirectWrite loader.
int wxe_has_fixed_face(void) { return 0; }
const uint16_t *wxe_family_name(unsigned index, const uint16_t *filter, int *fixed) {
  (void)index; (void)filter; (void)fixed;
  return NULL;
}
void wxe_gdi_signature(int fixed, uint32_t *out) { (void)fixed; memset(out, 0, 24); }

uint64_t wxe_display_luid(void) { return 1; }
static unsigned insets = 0x48009900; // top 25 and bottom 72 logical pixels
static unsigned error;
void SetLastError(unsigned code) { error = code; }
int GetSystemMetrics(int index) { return index == 0 ? 1024 : index == 1 ? 768 : 0; }
int GetSystemMetricsForDpi(int index, unsigned dpi) {
  unsigned base = index == 38 ? 104 : index == 39 ? 92 : 17;
  return (base * dpi + 48) / 96;
}
unsigned GetDpiForSystem(void) { return 144; }
unsigned WxePrimaryInsets(void) { return insets; }
#include "../../libs/libwxecore/system_parameters.h"

// Only ASCII faces are used by this host raster fixture. The guest probe
// exercises the actual Windows code page converter.
int MultiByteToWideChar(unsigned page, unsigned flags, const char *src, int n,
                        uint16_t *dst, int cap) {
  assert(!page && !flags && n > 0 && cap >= n);
  for (int i = 0; i < n; ++i) {
    assert((unsigned char)src[i] < 128);
    dst[i] = src[i];
  }
  return n;
}
int WideCharToMultiByte(unsigned page, unsigned flags, const uint16_t *src, int n,
                        char *dst, int cap, const char *fallback, int *used) {
  assert(!page && !flags && !fallback && !used && (!dst || cap >= n));
  for (int i = 0; dst && i < n; ++i) {
    assert(src[i] < 128);
    dst[i] = (char)src[i];
  }
  return n;
}
// Fonts above 256 pixels use the outlines of DirectWrite, not this raster code.
int wxe_large_text(const uint16_t *s, int n, void *request) {
  (void)s, (void)n, (void)request;
  return 0;
}
static Color section_pixels[8];
static int mapped;
void *MapViewOfFile(Handle section, unsigned access, unsigned high, unsigned low, size_t size) {
  assert(section == 17 && access == 2 && !high && low == 65536 && !mapped);
  if (size > sizeof(section_pixels))
    return NULL;
  mapped = 1;
  return section_pixels;
}
int UnmapViewOfFile(const void *view) {
  assert(mapped && view == section_pixels);
  mapped = 0;
  return 1;
}

static unsigned frames;
int WxeUpdateRegion(Handle hwnd, void *rect, unsigned capacity) {
  assert(hwnd && capacity);
  return GetClientRect(hwnd, rect) ? 2 : 0;
}
int ValidateRect(Handle hwnd, const int *area) { return hwnd && !area; }
Handle GetProcessHeap(void) { return 1; }
void *HeapAlloc(Handle heap, unsigned flags, size_t bytes) {
  assert(heap == 1 && (flags == 8 || flags == 0));
  return flags ? calloc(1, bytes) : malloc(bytes);
}
int HeapFree(Handle heap, unsigned flags, void *p) {
  assert(heap == 1 && !flags);
  free(p);
  return 1;
}
static Handle visible = 42;
static Handle sibling;
// A message-only window is valid but never owns a surface.
static Handle message_only = 0x7ffe0004;
enum { LAYERED = 0x4c };
int IsWindow(Handle hwnd) {
  return hwnd && (hwnd == visible || hwnd == sibling || hwnd == message_only || hwnd == LAYERED);
}
int WxeWindowRegion(Handle hwnd, unsigned flags, uint64_t tl, uint64_t br) {
  if (hwnd != visible)
    return 0;
  if (flags == 1)
    return (!tl && !br) || (tl == 6 && br == 0x0000000200000009ull);
  if (flags == 3)
    return tl == 0x00000001fffffffeull && br == 0x0000000500000003ull;
  return !flags && !tl && !br;
}
Handle wxe_class_background(Handle id) {
  return id == 43 ? 6 : GetStockObject(4);
}
static Color window_color = 0x112233;
static int frame_colors; // DrawEdge and DrawFrameControl use the 3D palette
Color GetSysColor(int i) { assert(i == 5 || frame_colors); return window_color; }
static const Handle child_dc_id = 0x40000005;
static unsigned child_frames;
static unsigned owner = 1;
unsigned GetCurrentThreadId(void) { return owner; }
Handle WxeGetSurface(Handle id) {
  if (!id) return visible;
  return id == child_dc_id || id == sibling || id == visible ? id : 0;
}
int WxeControlPixels(Handle id, unsigned w, unsigned h, const Color *data) {
  assert(id == child_dc_id && w == 6 && h == 4 && data[0] == 0xff0000);
  child_frames++;
  return 1;
}
// A layered window at 5, 6 that is 2 by 1 pixels large.
static Rect layer_place = {5, 6, 7, 7};
static Color layer_pixels[2];
intptr_t GetWindowLongPtrW(Handle id, int index) {
  return index == -20 && id == LAYERED ? 0x80000 : 0;
}
int SetWindowPos(Handle id, Handle after, int x, int y, int w, int h, unsigned flags) {
  assert(id == LAYERED && !after && flags == 0x15 && !w && !h); // moves only
  layer_place = (Rect){x, y, x + 2, y + 1};
  return 1;
}
int WxeLayerPixels(Handle id, int x, int y, unsigned w, unsigned h, int sx, int sy,
                   unsigned first, unsigned lines, const void *bits, const void *info, unsigned usage) {
  assert(id == LAYERED && !x && !y && w == 2 && h == 1 && !sx && !sy && !first && lines == 1 && info && !usage);
  memcpy(layer_pixels, bits, sizeof layer_pixels);
  return 1;
}
int WxeGetDisplayCaps(int index, ...) {
  if (index == CAP_CARD) {
    va_list more;
    va_start(more, index);
    const unsigned which = va_arg(more, unsigned);
    va_end(more);
    return which == 0 ? 0x10501af4 : which == 1 ? 0x11001af4 : 1;
  }
  return index == 88 ? 144 : index == 8 ? 1024 : index == 10 ? 768 : 0;
}
static int check_monitor(Handle id, Handle dc, const Rect *rect, intptr_t param) {
  assert(!dc && id == 1 && param == 47 && rect->right == 1024 && rect->bottom == 99);
  struct { MonitorInfo info; char device[32]; } out = { .info.size = sizeof(out) };
  assert(GetMonitorInfoA(id, &out.info) && out.info.monitor.bottom == 768);
  assert(out.info.work.top == 38 && out.info.work.bottom == 660);
  assert(!strcmp(out.device, "\\\\.\\DISPLAY1") && out.info.flags == 1);
  return 1;
}
static Rect client = {0, 0, 6, 4};
int GetClientRect(Handle id, Rect *out) {
  assert(id == visible || id == child_dc_id || id == sibling || id == LAYERED);
  *out = id == LAYERED ? (Rect){0, 0, 2, 1} : client;
  return 1;
}
int SetDIBitsToDevice(Handle id, int x, int y, unsigned w, unsigned h, int sx,
                      int sy, unsigned first, unsigned n, const void *bits,
                      const Header *info, unsigned usage) {
  assert((id == 42 || id == 43) && !x && !y && !sx && !sy && !first && !usage);
  assert(n == h && info->width == (int)w && info->height == -(int)h && info->depth == 32);
  // Like the kernel, which takes no picture smaller than the window.
  if ((int)w < client.right || (int)h < client.bottom) return 0;
  assert((int)w == client.right && (int)h == client.bottom);
  assert(((const Color *)bits)[0] == (id == 42 ? 0xff0000 : 0x563412));
  frames++;
  return h;
}

// Compare the clipped solid-span path with four original Bresenham
// strokes on both orientations, including wide overlapping corners.
static void check_borders(void) {
  Color reference[13 * 9], actual[13 * 9];
  for (int reversed = 0; reversed < 2; ++reversed) {
    Image a = {reference, 13, 9, reversed}, b = {actual, 13, 9, reversed};
    for (int x = -6; x <= 10; x += 2)
      for (int y = -4; y <= 8; y += 3)
        for (int width = 1; width <= 12; ++width) {
          memset(reference, 0, sizeof reference);
          memset(actual, 0, sizeof actual);
          Point p[] = {{x,y}, {x+8,y}, {x+8,y+5}, {x,y+5}};
          fill(&a, x, y, x+9, y+6, 0x112233);
          for (int i = 0; i < 4; ++i)
            raster_stroke_parts(&a, image_bounds(&a), p[i], p[(i+1)%4], 0, width, 0x88aa33, 13, NULL, 0);
          raster_rectangle(&b, image_bounds(&b), x, y, x+9, y+6, 1, 0x112233, 0, width, 0x88aa33, 13, NULL, 0);
          assert(!memcmp(reference, actual, sizeof reference));
          memset(actual, 0, sizeof actual);
          Rect inner = {2, 1, 10, 7};
          raster_rectangle(&b, inner, x, y, x+9, y+6, 1, 0x112233, 0, width, 0x88aa33, 13, NULL, 0);
          for (int j = 0; j < 9; ++j)
            for (int i = 0; i < 13; ++i)
              assert(row(&b, j)[i] == (i >= 2 && i < 10 && j >= 1 && j < 7 ? row(&a, j)[i] : 0));
        }
  }
}

typedef struct {
  unsigned flags, size, width, height, top, rows;
  uintptr_t mask;
  unsigned result[3];
} MaskRequest;
static int mask_calls;
int WxeDrawTextMask(Handle id, const uint16_t *text, int count, void *data) {
  MaskRequest *r = data;
  assert(id == 1 && count == 2);
  ++mask_calls;
  r->result[0] = text[0];
  if (r->mask)
    memset((void *)r->mask, text[1], r->width * r->rows);
  return 1;
}
static void test_text_collisions(void) {
  // 31 * 'A' + 'a' == 31 * 'B' + 'B'. Both keys must remain usable.
  const uint16_t keys[2][2] = {{'A', 'a'}, {'B', 'B'}};
  for (int i = 0; i < 8; ++i) {
    const uint16_t *text = keys[i % 2];
    unsigned char pixels[33] = {0};
    MaskRequest r = {.flags = 0x400, .size = 12, .width = 8, .height = 4};
    assert(wxe_text_request(1, text, 2, &r) && r.result[0] == text[0]);
    r.flags = 0;
    r.rows = 4;
    r.mask = (uintptr_t)pixels;
    assert(wxe_text_request(1, text, 2, &r) && r.result[0] == text[0]);
    assert(pixels[0] == text[1] && pixels[31] == text[1] && pixels[32] == 0);
  }
  assert(mask_calls == 4);
}

// Count and inspect whole shapes in an ordinary memory bitmap.
static int painted(Handle dc, Color color) {
  int n = 0;
  for (int y = 0; y < 16; ++y)
    for (int x = 0; x < 16; ++x) n += GetPixel(dc, x, y) == color;
  return n;
}
static void test_shapes(void) {
  Handle dc = CreateCompatibleDC(0), bitmap = CreateBitmap(16, 16, 1, 32, NULL);
  assert(dc && bitmap && SelectObject(dc, bitmap));
  const Rect all = {0, 0, 16, 16};
  const LogicalBrush red = {0, 0x0000ff, 0}, hatch = {2, 0x00ff00, 1}, bad = {9, 0, 0};
  Handle brush = CreateBrushIndirect(&red), lines = CreateBrushIndirect(&hatch);
  assert(brush && lines && !CreateBrushIndirect(&bad) && !CreateHatchBrush(6, 0));
  Handle old = SelectObject(dc, brush), pen = SelectObject(dc, GetStockObject(8)); // NULL_PEN
#define CLEAR() assert(FillRect(dc, &all, GetStockObject(4)))
  CLEAR();
  // The right and bottom edges are exclusive for polygons.
  assert(Polygon(dc, (Point[]){{2, 2}, {10, 2}, {10, 6}, {2, 6}}, 4) && painted(dc, 255) == 32);
  assert(GetPixel(dc, 2, 2) == 255 && GetPixel(dc, 10, 2) == 0 && GetPixel(dc, 2, 6) == 0);
  // A square inside another is a hole only in alternate mode.
  const Point two[] = {{0, 0}, {8, 0}, {8, 8}, {0, 8}, {2, 2}, {6, 2}, {6, 6}, {2, 6}};
  // The cut removes four pixels of the ring and twelve of the solid square.
  for (int mode = 1; mode <= 2; ++mode) {
    CLEAR();
    assert(SaveDC(dc) && ExcludeClipRect(dc, 3, 1, 5, 7) == 3);
    assert(SetPolyFillMode(dc, mode) && PolyPolygon(dc, two, (int[]){4, 4}, 2));
    assert(RestoreDC(dc, -1) && painted(dc, 255) == (mode == 1 ? 44 : 52));
  }
  CLEAR();
  assert(GetPolyFillMode(dc) == 1 && PolyPolygon(dc, two, (int[]){4, 4}, 2) && painted(dc, 255) == 48);
  assert(SetPolyFillMode(dc, 2) == 1 && PolyPolygon(dc, two, (int[]){4, 4}, 2) && painted(dc, 255) == 64);
  assert(SetPolyFillMode(dc, 1) == 2 && !SetPolyFillMode(dc, 3));
  CLEAR();
  assert(Ellipse(dc, 0, 0, 16, 16) && GetPixel(dc, 7, 7) == 255 && !GetPixel(dc, 0, 0) && !GetPixel(dc, 15, 15));
  int disk = painted(dc, 255);
  assert(disk > 150 && disk < 200);
  CLEAR();
  assert(RoundRect(dc, 0, 0, 16, 16, 6, 6) && painted(dc, 255) > disk && !GetPixel(dc, 0, 0) && GetPixel(dc, 0, 8) == 255);
  // Hatch gaps show the background only in opaque mode.
  CLEAR();
  SetBkColor(dc, 0xff0000);
  assert(FillRect(dc, &all, lines) && painted(dc, 0x00ff00) == 32 && painted(dc, 0xff0000) == 224);
  CLEAR();
  SetBkMode(dc, 1);
  assert(FillRect(dc, &all, lines) && painted(dc, 0x00ff00) == 32 && painted(dc, 0) == 224);
  CLEAR();
  Rect part = {2, 2, 6, 6};
  assert(InvertRect(dc, &part) && painted(dc, 0xffffff) == 16 && InvertRect(dc, &part) && painted(dc, 0) == 256);
  assert(DrawFocusRect(dc, &part) && painted(dc, 0xffffff) == 6 && DrawFocusRect(dc, &part) && painted(dc, 0) == 256);
  // Exclude the first two columns of the top two rows.
  assert(SaveDC(dc) && ExcludeClipRect(dc, 2, 2, 4, 4) == 3);
  assert(InvertRect(dc, &part) && RestoreDC(dc, -1));
  assert(painted(dc, 0xffffff) == 12 && GetPixel(dc, 2, 2) == 0);
  CLEAR();
  assert(SaveDC(dc) && ExcludeClipRect(dc, 2, 2, 4, 4) == 3);
  assert(DrawFocusRect(dc, &part) && RestoreDC(dc, -1));
  assert(painted(dc, 0xffffff) == 5 && GetPixel(dc, 2, 2) == 0);
  CLEAR();
  // The cut hides the corner and one more pixel on each of its two edges.
  assert(SaveDC(dc) && ExcludeClipRect(dc, 2, 2, 4, 4) == 3);
  assert(FrameRect(dc, &part, brush) && RestoreDC(dc, -1));
  assert(painted(dc, 255) == 9 && GetPixel(dc, 2, 2) == 0 && !GetPixel(dc, 4, 4));
  CLEAR();
  frame_colors = 1;
  assert(DrawEdge(dc, &part, 5, 0x200f) && part.left == 4 && part.right == 4);
  assert(DrawFrameControl(dc, &(Rect){0, 0, 16, 16}, 4, 0x400) && !DrawFrameControl(dc, &(Rect){0}, 9, 0));
  frame_colors = 0;
  Point at;
  assert(MoveToEx(dc, 3, 4, NULL) && Polyline(dc, two, 4) && GetCurrentPositionEx(dc, &at) && at.x == 3 && at.y == 4);
  assert(!Polyline(dc, two, 1) && !Polygon(dc, NULL, 3));
#undef CLEAR
  assert(SelectObject(dc, old) && SelectObject(dc, pen) && DeleteObject(brush) && DeleteObject(lines));
  assert(DeleteDC(dc) && DeleteObject(bitmap));
}

// Programs give premultiplied colors, the desktop takes plain ones.
static void test_layered(void) {
  Handle dc = CreateCompatibleDC(0);
  Header info = {.size = 40, .width = 2, .height = -1, .planes = 1, .depth = 32};
  Color *bits = NULL;
  Handle bitmap = CreateDIBSection(dc, &info, 0, (void **)&bits, 0, 0);
  assert(dc && bitmap && bits && SelectObject(dc, bitmap));
  int place[2] = {30, 40}, extent[2] = {2, 1}, origin[2] = {0, 0};
  unsigned char blend[4] = {0, 0, 255, 1};
  bits[0] = 0x80400080; // half opaque
  bits[1] = 0;
  assert(UpdateLayeredWindow(LAYERED, 0, place, extent, dc, origin, 0, blend, 2));
  assert(layer_place.left == 30 && layer_place.top == 40);
  assert(layer_pixels[0] == 0x808000ff && !layer_pixels[1]);
  blend[2] = 0; // the constant opacity counts as well
  assert(UpdateLayeredWindow(LAYERED, 0, NULL, extent, dc, origin, 0, blend, 2) && !(layer_pixels[0] >> 24));
  bits[0] = 0x00123456, bits[1] = 0x00ff0000; // red, while the key is blue
  assert(UpdateLayeredWindow(LAYERED, 0, NULL, extent, dc, origin, 0xff0000, NULL, 1));
  assert(layer_pixels[0] == 0xff123456 && layer_pixels[1] == 0xffff0000);
  assert(UpdateLayeredWindow(LAYERED, 0, NULL, extent, dc, origin, 0x0000ff, NULL, 1) && !layer_pixels[1]);
  assert(!UpdateLayeredWindow(visible, 0, NULL, extent, dc, origin, 0, blend, 2) && error == 87);
  assert(DeleteDC(dc) && DeleteObject(bitmap));
}
// The window grows while the program keeps its DC. Threads that present under
// the lock of the window lose one frame, the others bring it to the new size.
static void test_grown_window(void) {
  int w, h, pitch;
  Handle dc = GetDC(visible);
  wxe_dc_fit(dc);
  assert(FillRect(dc, &(Rect){0, 0, 6, 4}, GetStockObject(0)) && SetPixel(dc, 0, 0, 255) == 255);
  frames = 0;
  client = (Rect){0, 0, 9, 7};
  alarm(5); // a second lock by the same thread would never return
  void *token = wxe_begin_present(dc);
  assert(token && !wxe_dc_present(dc) && !frames);
  wxe_end_present(token);
  alarm(0);
  assert(GdiFlush() && frames == 1 && wxe_dc_pixels(dc, &w, &h, &pitch) && w == 9 && h == 7);
  assert(GetPixel(dc, 5, 3) == 0xffffff);
  // A copy beyond the old size reaches the new part of the window at once.
  client = (Rect){0, 0, 12, 7};
  assert(StretchBlt(dc, 0, 0, 12, 7, dc, 5, 3, 1, 1, SRCCOPY) && GetPixel(dc, 11, 6) == 0xffffff);
  assert(SetPixel(dc, 0, 0, 255) == 255 && ReleaseDC(visible, dc) && frames == 2);
  client = (Rect){0}; // minimized
  wxe_dc_dirty(dc);
  assert(BitBlt(dc, 12, 0, 1, 1, dc, 0, 0, SRCCOPY) && GetPixel(dc, 11, 6) == 0xffffff);
  client = (Rect){0, 0, 6, 4};
  wxe_gdi_destroy(visible);
  frames = 0;
  assert(!pixels);
}
static void bitfield_rows(void) {
  Handle dc = CreateCompatibleDC(0);
  DibInfo desc = {.info = {.size = 40, .width = 2, .height = 2, .planes = 1, .depth = 32, .compression = 3},
                  .masks = {0xff0000, 0xff00, 0xff}};
  void *bits;
  Handle bm = CreateDIBSection(dc, &desc.info, 0, &bits, 0, 0);
  assert(dc && bm && bits);
  Color in[4] = {0xfe021324, 0xff526374, 0x008899aa, 0x20304050}, out[4] = {0};
  memcpy(bits, in, sizeof(in));
  memset(&desc, 0, sizeof(desc));
  assert(GetObjectW(bm, sizeof(desc), &desc) == sizeof(desc) && desc.info.compression == 3);
  assert(GetDIBits(dc, bm, 0, 2, out, &desc.info, 0) == 2 && !memcmp(in, out, sizeof(in)));
  desc.info.height = -2;
  assert(GetDIBits(dc, bm, 0, 1, out, &desc.info, 0) == 1 && out[0] == in[2] && out[1] == in[3]);
  desc.masks[0] = 0xff;
  assert(!GetDIBits(dc, bm, 0, 2, out, &desc.info, 0));
  assert(DeleteObject(bm) && DeleteDC(dc));
}

static void test_paint_row(void) {
  Rect parts[] = {{60, 1, 65, 3}, {64, 2, 128, 4}, {MAX_EDGE - 1, 2, MAX_EDGE, 4}};
  Surface slot = {.paint_parts = parts, .paint_count = 3};
  Rect clip = {63, 0, MAX_EDGE, 6};
  uint64_t bits[MAX_EDGE / 64 + 1];
  memset(bits, 0xaa, sizeof bits);
  for (int y = 0; y <= 4; ++y) {
    assert(paint_row(&slot, clip, y, bits) == (y == 4 ? clip.bottom : y + 1));
    for (int x = 0; x < MAX_EDGE; ++x) {
      int covered = (y >= 1 && y < 3 && x >= 63 && x < 65) ||
                    (y >= 2 && y < 4 && ((x >= 64 && x < 128) || x == MAX_EDGE - 1));
      assert(((bits[x / 64] >> (x % 64)) & 1) == (unsigned)covered);
    }
    assert(bits[MAX_EDGE / 64] == UINT64_C(0xaaaaaaaaaaaaaaaa));
  }
}

// One wide XOR stamp crosses both tile boundaries. The overlap is drawn
// once, and the empty column and the pixels outside the pen remain clear.
static void test_wide_line_clip(void) {
  static Color pixels[134 * 134];
  Image im = {pixels, 134, 134, 0};
  Rect parts[] = {{0, 0, 120, 134}, {100, 0, 129, 134}, {130, 0, 134, 134}};
  raster_stroke_parts(&im, image_bounds(&im), (Point){67, 67}, (Point){68, 67},
                      0, 130, 0xffffff, 7, parts, 3);
  for (int y = 0; y < 134; ++y)
    for (int x = 0; x < 134; ++x) {
      int drawn = x >= 2 && x < 132 && x != 129 && y >= 2 && y < 132;
      assert(row(&im, y)[x] == (drawn ? 0xffffffu : 0));
    }
}

static void test_wide_line_cut(void) {
  Color pixels[49] = {0};
  Image im = {pixels, 7, 7, 0};
  ClipHole hole = {{2, 2, 4, 5}, 1};
  Rect parts[] = {{1, 0, 5, 7}, {3, 0, 7, 7}};
  stroke_clipped(&im, image_bounds(&im), &hole, (Point){3, 3}, (Point){4, 3},
                 0, 7, 0xffffff, 7, parts, 2);
  for (int y = 0; y < 7; ++y)
    for (int x = 0; x < 7; ++x) {
      int cut = x >= 2 && x < 4 && y >= 2 && y < 5;
      assert(row(&im, y)[x] == (x && !cut ? 0xffffffu : 0));
    }
}

static void test_focus_overlap(void) {
  Color pixels[32] = {0};
  Image im = {pixels, 8, 4, 0};
  Rect parts[] = {{0, 0, 5, 4}, {2, 0, 8, 4}};
  raster_focus(&im, image_bounds(&im), (Rect){1, 0, 7, 4}, parts, 2);
  // Overlaps must not cancel the top edge or introduce vertical edges.
  assert(pixels[2] == 0xffffff && pixels[4] == 0xffffff && pixels[6] == 0xffffff);
  assert(!pixels[0] && !pixels[9] && !pixels[18] && !pixels[22]);
}

static void test_rectangle_union(void) {
  Color pixels[40] = {0};
  Image im = {pixels, 10, 4, 0};
  Rect parts[] = {{0, 0, 4, 4}, {2, 0, 5, 4}, {7, 0, 10, 4}};
  for (int pass = 0; pass < 2; ++pass) {
    raster_rectangle(&im, image_bounds(&im), 0, 0, 10, 4, 0, 0, 0, 1, 0xffffff, 7, parts, 3);
    for (int y = 0; y < 4; ++y)
      for (int x = 0; x < 10; ++x) {
        int edge = !x || x == 9 || !y || y == 3;
        assert(row(&im, y)[x] == (!pass && edge && (x < 5 || x >= 7) ? 0xffffffu : 0));
      }
  }
}

int main(void) {
  test_rectangle_union();
  test_focus_overlap();
  test_wide_line_clip();
  test_wide_line_cut();
  test_paint_row();
  bitfield_rows();
  test_grown_window();
  test_layered();
  test_shapes();
  test_text_collisions();
  Handle outer = GetDC(0), inner = GetDC(0);
  assert(outer && inner && outer != inner && !DeleteDC(outer));
  assert(WindowFromDC(outer) == 1 && WindowFromDC(inner) == 1);
  Handle local = GetWindowDC(visible), memory = CreateCompatibleDC(0);
  assert(local && WindowFromDC(local) == visible && WindowFromDC(GetDC(visible)) == visible);
  assert(memory && !WindowFromDC(memory) && DeleteDC(memory));
  owner = 2;
  assert(!WindowFromDC(outer) && !WindowFromDC(local));
  owner = 1;
  assert(ReleaseDC(visible, local) && !WindowFromDC(local));
  union { OutlineW w; OutlineA a; char bytes[320]; } outline;
  assert(GetOutlineTextMetricsW(outer, 0, NULL) == 284);
  assert(GetOutlineTextMetricsW(outer, 232, &outline) == 232 && !outline.w.names[0]);
  assert(GetOutlineTextMetricsW(outer, 320, &outline) == 284 && outline.w.size == 284);
  assert(outline.w.body.em == 2048 && outline.w.body.descent < 0 && outline.w.body.ascent > 0);
  assert(outline.w.names[0] == 232 && !memcmp(outline.bytes + outline.w.names[2], u"Regular", 16));
  assert(GetOutlineTextMetricsA(outer, 320, &outline) == 258 && outline.a.size == 258);
  assert(outline.a.body.em == 2048 && !strcmp(outline.bytes + outline.a.names[1], "Inter"));
  // Negative LOGFONT heights specify em pixels. Inter rounds the two
  // distances from the baseline separately at 96 and 144 DPI.
  // Positive and default heights include the internal leading.
  static const struct { int height, em, ascent, descent; } sizes[] = {
    {-12, 12, 12, 3}, {-18, 18, 17, 4}, {15, 12, 12, 3}, {0, 13, 13, 3},
  };
  for (unsigned i = 0; i < sizeof sizes / sizeof *sizes; ++i) {
    Handle font = CreateFontW(sizes[i].height, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, u"Segoe UI");
    Handle old = SelectObject(outer, font);
    TextMetrics tm;
    assert(font && old && GetTextMetricsW(outer, &tm));
    assert(tm.ascent == sizes[i].ascent && tm.descent == sizes[i].descent);
    assert(tm.height == tm.ascent + tm.descent && tm.height - tm.internal == sizes[i].em);
    assert(wxe_font_height(font) == sizes[i].em);
    assert(GetOutlineTextMetricsW(outer, sizeof outline, &outline) == 284);
    assert(outline.w.body.ascent == tm.ascent && outline.w.body.descent == -tm.descent);
    assert(SelectObject(outer, old) == font && DeleteObject(font));
  }
  uint16_t face_out[8] = {0};
  char short_face[4] = "!!!";
  assert(GetTextFaceW(outer, 0, NULL) == 6 && GetTextFaceW(outer, 8, face_out) == 6);
  assert(!memcmp(face_out, u"Inter", 12) && !GetTextFaceW(0, 8, face_out));
  assert(GetTextFaceA(outer, 3, short_face) == 2 && !strcmp(short_face, "In"));
  Handle before_fixed = SelectObject(outer, GetStockObject(16));
  assert(before_fixed && !wxe_fixed_size(outer) && !wxe_fixed_width(outer));
  assert(GetTextFaceW(outer, 8, face_out) == 6 && !memcmp(face_out, u"Inter", 12));
  assert(SelectObject(outer, before_fixed) == GetStockObject(16));
  assert(SetTextColor(outer, 0x9876) == 0 && !GetTextColor(inner));
  assert(ReleaseDC(0, inner) && !ReleaseDC(0, inner));
  // HWND_MESSAGE windows still provide font metrics and device caps.
  Handle metric = GetDC(message_only), hidden = GetWindowDC(message_only);
  assert(metric && hidden && metric != hidden && WindowFromDC(metric) == message_only);
  assert(GetObjectType(metric) == 3 && GetDeviceCaps(metric, 12) == GetDeviceCaps(outer, 12));
  assert(SelectObject(metric, GetStockObject(17)) && !wxe_dc_pixels(metric, &(int){0}, &(int){0}, &(int){0}));
  assert(!ReleaseDC(visible, metric) && ReleaseDC(message_only, metric) && !ReleaseDC(message_only, metric));
  assert(ReleaseDC(message_only, hidden) && !GetDC(0x7ffe0005));
  assert(GetTextColor(outer) == 0x9876 && ReleaseDC(0, outer));
  Color caret_bits[4] = {0, 0xff00, 0, 0};
  Surface caret = {.bitmap.image = {caret_bits, 2, 2, 0}, .caret_x = -1,
                   .caret_width = 3, .caret_height = 2, .gray = 1};
  invert_caret(&caret);
  assert(caret_bits[0] == 0xffffff && caret_bits[1] == 0xff00 && !caret_bits[2] && caret_bits[3] == 0xffffff);
  invert_caret(&caret);
  assert(!caret_bits[0] && caret_bits[1] == 0xff00 && !caret_bits[2] && !caret_bits[3]);
  check_borders();
  AppBarData bar = { .size = sizeof bar };
  assert(SHAppBarMessage(5, &bar) && bar.edge == 1 && bar.rect[2] == 1024 && bar.rect[3] == 38);
  insets = 0x00308020;
  uint32_t work[4];
  unsigned x, y, metrics[127] = {504};
  assert(!GetDpiForMonitor(1, 0, &x, &y) && x == 144 && y == 144);
  assert(!GetDpiForMonitor(1, 2, &x, &y) && x == 96 && y == 96);
  assert(GetDpiForMonitor(2, 0, &x, &y) == 0x80070057u);
  assert(SystemParametersInfoForDpi(0x29, 504, metrics, 0, 192));
  assert(metrics[2] == 34 && (int)metrics[6] == -24 && (int)metrics[102] == -24);
  const unsigned system_fonts[] = {6, 31, 56, 79, 102};
  for (unsigned i = 0; i < 5; ++i)
    assert(!memcmp(metrics + system_fonts[i] + 7, face_out, 14));
  metrics[0] = 108;
  assert(SystemParametersInfoForDpi(0x2d, 108, metrics, 0, 144));
  assert(metrics[1] == 156 && metrics[2] == 138 && (int)metrics[4] == -18);
  assert(!SystemParametersInfoForDpi(0x30, 0, work, 0, 144) && error == 87);
  assert(SystemParametersInfoW(0x30, 0, work, 0));
  assert(work[0] == 48 && work[1] == 0 && work[2] == 952 && work[3] == 768);
  assert(!SHAppBarMessage(5, &bar) && error == 1168 && bar.rect[3] == 38);
  insets = 0x48009900;
  Rect clip = {12, 0, 2000, 99};
  assert(EnumDisplayMonitors(0, &clip, check_monitor, 47));
  assert(!MonitorFromPoint((Point){-1, 200}, 0));
  assert(MonitorFromPoint((Point){1023, 767}, 0) == 1);
  assert(MonitorFromWindow(42, 0) == 1);
  assert(MonitorFromRect(&(Rect){-1, -3, 1, 1}, 0) == 1);
  assert(!MonitorFromRect(&(Rect){-2, 0, 0, 8}, 0));
  assert(!MonitorFromRect(&(Rect){1024, 0, 1200, 8}, 0));
  assert(!MonitorFromRect(&(Rect){10, 0, 10, 8}, 0));
  assert(MonitorFromRect(&(Rect){1024, 0, 1200, 8}, 1) == 1);
  assert(MonitorFromRect(&(Rect){1024, 0, 1200, 8}, 2) == 1);
  DisplayDeviceW device = {.bytes = sizeof device};
  DisplayDeviceA ansi = {.bytes = sizeof ansi};
  assert(EnumDisplayDevicesW(0, 0, &device, 0) && device.flags == 5 && device.bytes == 840);
  assert(EnumDisplayDevicesW(device.name, 0, &device, 1) && device.flags == 3 && device.name[13] == 'M');
  assert(!EnumDisplayDevicesW(0, 1, &device, 0) && !EnumDisplayDevicesW(device.name, 0, &device, 0));
  assert(EnumDisplayDevicesA(0, 0, &ansi, 0) && !strcmp(ansi.name, "\\\\.\\DISPLAY1") && !ansi.key[0]);
  assert(!strcmp(ansi.id, "PCI\\VEN_1AF4&DEV_1050&SUBSYS_11001AF4&REV_01"));
  ansi.bytes = 423;
  assert(!EnumDisplayDevicesA(0, 0, &ansi, 0) && !EnumDisplayDevicesW(0, 0, 0, 0));
  const uint16_t monitor[] = {'D','I','S','P','L','A','Y',0};
  Handle screen = CreateDCA("display", NULL, NULL, NULL);
  Handle other = CreateDCW(monitor, NULL, NULL, NULL);
  assert(screen && other && screen != other && GetDeviceCaps(screen, 88) == 144);
  Rect clip_bounds;
  assert(GetClipBox(screen, &clip_bounds) == 2 && clip_bounds.right == 1024 && clip_bounds.bottom == 768);
  assert(GetNearestColor(screen, 0x02123456) == 0x123456);
  assert(!GetNearestColor(screen, 0));
  assert(GetNearestColor(0, 0) == UINT32_MAX && error == 6);
  assert(GetObjectType(screen) == 3 && GetObjectType(other) == 3);
  assert(DeleteDC(screen) && DeleteDC(other) && !GetDeviceCaps(screen, 88));
  assert(!CreateDCA("printer", NULL, NULL, NULL));
  // An empty device name and the monitor name also select the screen.
  const uint16_t none[] = {0};
  const char *name = "\\\\.\\DISPLAY1";
  Handle named[] = {CreateDCW(monitor, none, NULL, NULL), CreateDCA("DISPLAY", name, NULL, NULL),
                    CreateDCA(name, NULL, NULL, NULL), CreateDCA(NULL, name, NULL, NULL)};
  for (int i = 0; i < 4; ++i)
    assert(GetDeviceCaps(named[i], 88) == 144 && DeleteDC(named[i]));
  assert(!CreateDCA(NULL, NULL, NULL, NULL) && !CreateDCA("DISPLAY", "printer", NULL, NULL));
  assert(!CreateDCA("DISPLAY", "\\\\.\\DISPLAY2", NULL, NULL));
  Paint ps;
  Handle window = BeginPaint(42, &ps);
  assert(window == 42 && ps.dc == 42 && ps.rect.bottom == 4);
  Handle a = CreateCompatibleDC(window), b = CreateCompatibleDC(0);
  assert(!GetObjectType(screen) && !GetObjectType(0) && !GetObjectType(453));
  assert(GetObjectType(window) == 3 && GetObjectType(child_dc_id) == 3);
  assert(GetObjectType(a) == 10 && GetObjectType(b) == 10);
  assert(GetObjectType(GetCurrentObject(a, 7)) == 7);
  struct { uint16_t version, count; Color entries[2]; } source_palette =
      {0x300, 2, {0x010203, 0x112233}};
  Handle palette = CreatePalette((const LogicalPalette *)&source_palette);
  Handle standard = GetStockObject(15);
  uint16_t entries;
  Color last[2] = {0, 0};
  source_palette.entries[1] = 0;
  assert(palette && GetObjectType(palette) == 5 && GetObjectType(standard) == 5);
  assert(GetObjectW(palette, 2, &entries) == 2 && entries == 2);
  assert(GetPaletteEntries(palette, 1, 2, last) == 1 && last[0] == 0x112233 && !last[1]);
  assert(GetPaletteEntries(standard, 0, 0, NULL) == 20 && !SelectObject(a, palette));
  assert(SelectPalette(a, palette, 0) == standard && !RealizePalette(a));
  assert(SaveDC(a) && SelectPalette(a, standard, 1) == palette && !DeleteObject(palette));
  assert(RestoreDC(a, -1) && GetCurrentObject(a, 5) == palette);
  assert(SelectPalette(a, standard, 0) == palette && DeleteObject(palette));
  assert(!SelectPalette(a, palette, 0) && RealizePalette(0) == ~0u);
  assert(GetObjectType(GetStockObject(7)) == 1 && GetObjectType(GetStockObject(0)) == 2);
  assert(GetObjectType(GetStockObject(17)) == 6);
  Handle region_type = CreateRectRgn(0, 0, 3, 5);
  assert(GetObjectType(region_type) == 8 && DeleteObject(region_type) && !GetObjectType(region_type));
  {
    Handle sheet = wxe_checkbox_bitmap();
    assert(sheet && GetObjectType(sheet) == 7);
    Image *im = &object(sheet)->image;
    assert(im->w == 52 && im->h == 39);
    assert(row(im, 7)[6] == 0xffffff && row(im, 7)[19] == 0);
    assert(row(im, 19)[6] == 0xffffff && row(im, 19)[19] == 0);
    assert(row(im, 33)[19] == 0x808080);
    assert(DeleteObject(sheet));
  }
  assert(GetDeviceCaps(window, 88) == 144 && GetDeviceCaps(a, 88) == 144);
  assert(!GetDeviceCaps(0, 88) && !GetDeviceCaps(453, 88));
  {
    Handle dc = CreateCompatibleDC(0), bitmap = CreateBitmap(16, 16, 1, 32, NULL);
    Handle prev = SelectObject(dc, bitmap);
    Point old, p = {2, 3};
    assert(prev && GetMapMode(dc) == 1 && !SetMapMode(dc, 9));
    assert(!SetWindowOrgEx(0, 0, 0, NULL) && !GetViewportOrgEx(dc, NULL));
    assert(SetWindowOrgEx(dc, 1, 2, &old) && !old.x && !old.y);
    assert(SetViewportOrgEx(dc, 5, 6, &old) && !old.x && !old.y);
    assert(GetViewportOrgEx(dc, &old) && old.x == 5 && old.y == 6);
    assert(GetWindowOrgEx(a, &old) && !old.x && !old.y);
    assert(!OffsetWindowOrgEx(dc, INT32_MAX, 0, NULL));
    assert(OffsetWindowOrgEx(dc, -2, 1, &old) && old.x == 1 && old.y == 2);
    assert(OffsetWindowOrgEx(dc, 2, -1, &old) && old.x == -1 && old.y == 3);
    assert(GetWindowOrgEx(a, &old) && !old.x && !old.y);
    assert(LPtoDP(dc, &p, 1) && p.x == 6 && p.y == 7);
    assert(DPtoLP(dc, &p, 1) && p.x == 2 && p.y == 3);
    assert(SetPixel(dc, 2, 3, 0xff00ff) == 0xff00ff);
    assert(SetMapMode(dc, 8) == 1 && !SetWindowExtEx(dc, 0, 1, NULL));
    assert(SetWindowExtEx(dc, 3, 4, &old) && old.x == 1 && old.y == 1);
    assert(SetViewportExtEx(dc, 6, -8, NULL));
    assert(LPtoDP(dc, &p, 1) && p.x == 7 && p.y == 4);
    assert(DPtoLP(dc, &p, 1) && p.x == 2 && p.y == 3);
    assert(SetPixel(dc, 2, 3, 0xabcdef) == 0xabcdef);
    World scale = {1.5f, 0, 0, 2, 0.25f, -1}, shear = {1, 1, 0, 1, 0, 0};
    assert(!SetWorldTransform(dc, &scale) && SetGraphicsMode(dc, 2) == 1);
    assert(SetWorldTransform(dc, &scale) && !SetWorldTransform(dc, &shear));
    // World and page transforms compose before rounding, including negative extents.
    assert(LPtoDP(dc, &p, 1) && p.x == 10 && p.y == 0);
    assert(DPtoLP(dc, &p, 1) && p.x == 2 && p.y == 3);
    assert(!SetGraphicsMode(dc, 1) && ModifyWorldTransform(dc, NULL, 1));
    assert(SetGraphicsMode(dc, 1) == 2);
    assert(SetMapMode(dc, 7) == 8 && SetWindowExtEx(dc, 1, 1, NULL));
    assert(SetViewportExtEx(dc, 10, -5, NULL));
    assert(GetViewportExtEx(dc, &old) && old.x == 5 && old.y == -5);
    assert(SetMapMode(dc, 6) == 7);
    p = (Point){1441, 1442};
    assert(LPtoDP(dc, &p, 1) && p.x == 149 && p.y == -138);
    assert(SetMapMode(dc, 1) == 6);
    assert(SetWindowOrgEx(dc, 0, 0, NULL) && SetViewportOrgEx(dc, 0, 0, NULL));
    assert(GetPixel(dc, 6, 7) == 0xff00ff && GetPixel(dc, 7, 4) == 0xabcdef);
    assert(SelectObject(dc, prev) == bitmap && DeleteObject(bitmap) && DeleteDC(dc));
  }
  {
    uint8_t bits[] = {0x80, 0, 0x80, 0x55, 0x40, 0, 0, 0xff};
    Handle mono = CreateBitmap(17, 2, 1, 1, bits);
    Handle color = CreateBitmap(17, 2, 1, 32, NULL);
    Handle empty = CreateBitmap(0, 5, 1, 32, NULL);
    LogicalBitmap bm;
    assert(mono && color && empty && GetObjectW(mono, sizeof bm, &bm) == sizeof bm &&
           bm.width == 17 && bm.height == 2 && bm.stride == 4 && bm.depth == 1 && !bm.bits);
    assert(GetObjectW(empty, sizeof bm, &bm) && bm.width == 1 && bm.height == 1 && bm.depth == 1);
    assert(DeleteObject(empty) && !CreateBitmap(-1, 2, 1, 1, bits) && !CreateBitmap(1, 1, 2, 1, bits));
    Handle prev_a = SelectObject(a, mono), prev_b = SelectObject(b, color);
    assert(prev_a && prev_b && !DeleteObject(mono));
    assert(GetNearestColor(a, 0x7f7f7f) == 0 && GetNearestColor(a, 0x808080) == 0xffffff);
    assert(GetNearestColor(b, 0x123456) == 0x123456);
    Color old_text = SetTextColor(b, 0x112233), old_bg = SetBkColor(b, 0xaaff33);
    assert(BitBlt(b, 0, 0, 17, 2, a, 0, 0, SRCCOPY));
    assert(GetPixel(b, 0, 0) == 0xaaff33 && GetPixel(b, 1, 0) == 0x112233 &&
           GetPixel(b, 16, 0) == 0xaaff33 && GetPixel(b, 1, 1) == 0xaaff33);
    assert(BitBlt(a, 0, 0, 17, 2, b, 0, 0, SRCCOPY));
    assert(GetPixel(a, 0, 0) == 0xffffff && GetPixel(a, 1, 0) == 0);
    SetTextColor(b, old_text);
    SetBkColor(b, old_bg);
    assert(SelectObject(a, prev_a) == mono && SelectObject(b, prev_b) == color);
    assert(DeleteObject(mono) && DeleteObject(color));
  }
  {
    uint8_t bits[] = {0x80, 0, 0x40, 0};
    Handle source = CreateBitmap(2, 2, 1, 1, bits);
    Handle brush = CreatePatternBrush(source);
    Handle dest = CreateBitmap(6, 4, 1, 32, NULL);
    Handle saved = SelectObject(a, dest);
    assert(saved && brush && DeleteObject(source) && !CreatePatternBrush(source));
    Point origin;
    Color text = SetTextColor(a, 0x110022), bg = SetBkColor(a, 0x334455);
    assert(SetBrushOrgEx(a, 1, -2, &origin));
    Rect area = {-2, -2, 5, 5};
    assert(FillRect(a, &area, brush));
    assert(GetPixel(a, 0, 0) == 0x110022 && GetPixel(a, 1, 0) == 0x334455);
    assert(GetPixel(a, 4, 1) == 0x334455 && GetPixel(a, 5, 1) == 0);
    SetTextColor(a, text);
    SetBkColor(a, bg);
    SetBrushOrgEx(a, origin.x, origin.y, NULL);
    assert(SelectObject(a, saved) == dest && DeleteObject(dest) && DeleteObject(brush));
  }
  assert(!CreateCompatibleBitmap(a, -1, 1) &&
         !CreateCompatibleBitmap(b, 1, 8193));
  Rect bounds;
  Handle mask = CreateRectRgn(-2, 1, 3, 5);
  assert(mask && !SetWindowRgn(43, mask, 1) && PtInRegion(mask, 2, 4));
  Handle shape_copy = CreateRectRgn(1, 1, 2, 2);
  assert(!GetWindowRgn(42, shape_copy) && PtInRegion(shape_copy, 1, 1));
  assert(SetWindowRgn(42, mask, 1) && !DeleteObject(mask));
  assert(!GetWindowRgn(43, shape_copy) && !GetWindowRgn(42, mask));
  assert(GetWindowRgn(42, shape_copy) == 2 && GetRgnBox(shape_copy, &bounds) == 2);
  assert(bounds.left == -2 && bounds.top == 1 && bounds.right == 3 && bounds.bottom == 5);
  assert(SetRectRgn(shape_copy, 0, 0, 0, 0) && GetWindowRgn(42, shape_copy) == 2);
  assert(GetClipBox(window, &clip_bounds) == 2 && !clip_bounds.left && clip_bounds.top == 1 && clip_bounds.bottom == 4 && clip_bounds.right == 3);
  assert(PtVisible(window, 2, 1) && !PtVisible(window, 3, 1) && PtVisible(0, 2, 1) == -1);
  assert(RectVisible(window, &(Rect){-1,0,1,2}) && !RectVisible(window, &(Rect){0,0,2,1}));
  assert(SetWindowRgn(42, CreateRectRgn(6, 0, 9, 2), 0));
  assert(GetClipBox(window, &clip_bounds) == 1 && !clip_bounds.left && !clip_bounds.right && !clip_bounds.top && !clip_bounds.bottom);
  assert(!PtVisible(window, 0, 0) && !RectVisible(window, &(Rect){-1,-1,2,2}));
  assert(SetWindowRgn(42, CreateRectRgn(0, 0, 0, 0), 0));
  assert(GetWindowRgn(42, shape_copy) == 1 && GetRgnBox(shape_copy, &bounds) == 1);
  assert(SetWindowRgn(42, 0, 0));
  assert(!GetWindowRgn(42, shape_copy) && DeleteObject(shape_copy));
  assert(GetClipBox(window, &clip_bounds) == 2 && clip_bounds.right == 6 && clip_bounds.bottom == 4);
  assert(!GetClipBox(screen, &clip_bounds) && clip_bounds.right == 6 && !GetClipBox(window, NULL));
  assert(GetClipBox(a, &clip_bounds) == 2 && clip_bounds.right == 1 && clip_bounds.bottom == 1);
  Handle r = CreateRectRgn(8, 3, -2, -4);
  assert(r && !SelectObject(a, r) && GetRgnBox(r, &bounds) == 2);
  assert(bounds.left == -2 && bounds.top == -4 && PtInRegion(r, -2, -4) && !PtInRegion(r, 8, 0));
  Handle other_region = CreateRectRgnIndirect(&bounds);
  assert(other_region && EqualRgn(r, other_region) && !OffsetRgn(r, INT32_MAX, 0) && EqualRgn(r, other_region));
  assert(OffsetRgn(r, -10, 0) == 2 && !RectInRegion(r, &bounds) && !EqualRgn(r, other_region));
  assert(OffsetRgn(r, 1, 0) == 2 && RectInRegion(r, &bounds));
  assert(SetRectRgn(r, 3, -1, 3, 8) && OffsetRgn(r, 1, 0) == 1 && !RectInRegion(r, &bounds));
  assert(GetRgnBox(r, &bounds) == 1 && !bounds.left && !bounds.bottom);
  assert(DeleteObject(other_region) && DeleteObject(r) && !GetRgnBox(r, &bounds));
  // Overlap, aliasing and horizontal/vertical coalescing.
  Handle ring = CreateRectRgn(0, 0, 10, 10), hole = CreateRectRgn(3, 3, 7, 7);
  Handle clone = CreateRectRgn(0, 0, 0, 0);
  assert(CombineRgn(ring, ring, hole, 4) == 3 && !PtInRegion(ring, 4, 4));
  assert(CombineRgn(clone, ring, 0, 5) == 3 && EqualRgn(clone, ring));
  assert(CombineRgn(ring, hole, ring, 2) == 2 && PtInRegion(ring, 4, 4));
  assert(CombineRgn(ring, clone, ring, 3) == 2 && EqualRgn(ring, hole));
  assert(!CombineRgn(ring, hole, 0, 1) && EqualRgn(ring, hole));
  assert(!CombineRgn(ring, hole, hole, 0) && EqualRgn(ring, hole));
  assert(CombineRgn(ring, ring, clone, 1) == 1);
  assert(CombineRgn(clone, clone, clone, 3) == 1);
  for (int i = 0; i < 30; ++i) {
    assert(SetRectRgn(hole, 2*i, 0, 2*i+1, 50));
    assert(CombineRgn(ring, ring, hole, 2) == (i ? 3 : 2));
    assert(SetRectRgn(hole, 0, 2*i, 50, 2*i+1));
    assert(CombineRgn(clone, clone, hole, 2) == (i ? 3 : 2));
  }
  assert(CombineRgn(ring, ring, clone, 1) == 3 && GetRgnBox(ring, &bounds) == 3);
  assert(bounds.right == 49 && bounds.bottom == 49);
  for (int y = 0; y < 50; ++y)
    for (int x = 0; x < 50; ++x)
      assert(PtInRegion(ring, x, y) == !(x%2 || y%2));
  assert(DeleteObject(ring) && DeleteObject(clone) && DeleteObject(hole));
  Handle small = CreateCompatibleBitmap(window, 3, 2);
  assert(GetCurrentObject(a, 1) == GetStockObject(7) && GetCurrentObject(a, 2) == GetStockObject(0));
  assert(GetCurrentObject(a, 6) == GetStockObject(13) && !GetCurrentObject(a, 3));
  assert(!GetCurrentObject(0, 7) && !GetCurrentObject(window, 7));
  Handle original = GetCurrentObject(a, 7);
  Handle a0 = SelectObject(a, small);
  assert(original && a0 == original && GetCurrentObject(a, 7) == small && GetCurrentObject(b, 7) == original);
  assert(GetClipBox(a, &clip_bounds) == 2 && clip_bounds.right == 3 && clip_bounds.bottom == 2);
  assert(a0 && !DeleteObject(small) && !SelectObject(b, small));
  assert(!GetLayout(a) && !SetLayout(a, 0) && SetLayout(a, 1) == UINT32_MAX &&
         GetLayout(0) == UINT32_MAX && GetLayout(a) == 0);
  assert(!RestoreDC(a, -1) && SaveDC(a) == 1 && !SetTextAlign(a, 6));
  assert(SaveDC(a) == 2 && SetTextAlign(a, 2) == 6 && !RestoreDC(a, -3));
  assert(!RestoreDC(a, 0) && RestoreDC(a, -1) && GetTextAlign(a) == 6);
  assert(SaveDC(a) == 2 && !SetTextColor(a, 0xabcdef) && RestoreDC(a, 1) &&
         !GetTextColor(a) && !RestoreDC(a, 1));
  assert(GetTextAlign(0) == UINT32_MAX && GetTextAlign(a) == 0);
  assert(!SetTextAlign(a, 2 | 8) && GetTextAlign(a) == 10 && !GetTextAlign(b));
  assert(GetBkMode(a) == 2 && GetBkColor(a) == 0xffffff && GetTextColor(a) == 0);
  assert(TextOutA(a, 1, 16, " ", 1) && GetPixel(a, 0, 0) == 0xffffff && !GetPixel(a, 1, 0));
  assert(SetPixel(a, 0, 0, 0) == 0 && SetPixel(a, 0, 1, 0) == 0 && SetTextAlign(a, 0) == 10);
  Handle system = GetSysColorBrush(5);
  assert(system && system == GetSysColorBrush(5) && GetObjectType(system) == 2);
  assert(!GetSysColorBrush(-1) && !GetSysColorBrush(31));
  assert(FillRect(a, &(Rect){0, 0, 1, 1}, system) && GetPixel(a, 0, 0) == window_color);
  window_color = 0;
  assert(FillRect(a, &(Rect){0, 0, 1, 1}, system) && GetPixel(a, 0, 0) == 0);
  window_color = 0x112233;
  assert(!DeleteObject(system) && GetObjectType(system) == 2);
  Handle red = CreateSolidBrush(255);
  Handle sub = CreateRectRgn(1, 0, 2, 1), out_mask = CreateRectRgn(0, 0, 0, 0);
  assert(!GetClipRgn(a, out_mask) && SelectClipRgn(a, sub) == 2 && DeleteObject(sub));
  assert(!SelectClipRgn(a, red) && GetClipRgn(a, out_mask) == 1 && PtInRegion(out_mask, 1, 0));
  assert(!GetClipRgn(b, out_mask) && !PtInRegion(out_mask, 0, 0));
  assert(FillRect(a, &(Rect){0, 0, 3, 2}, red));
  assert(GetPixel(a, 0, 0) == UINT32_MAX && SetPixel(a, 2, 1, 7) == UINT32_MAX);
  assert(SelectClipRgn(a, 0) == 2 && !GetPixel(a, 0, 0) && GetPixel(a, 1, 0) == 255);
  assert(ExcludeClipRect(a, 1, 0, 2, 1) == 3);
  assert(GetPixel(a, 1, 0) == UINT32_MAX && SetPixel(a, 1, 0, 0) == UINT32_MAX);
  assert(SetViewportOrgEx(a, 1, 0, NULL));
  assert(!PtVisible(a, 0, 0) && PtVisible(a, 1, 0));
  assert(!RectVisible(a, &(Rect){0, 0, 1, 1}) && RectVisible(a, &(Rect){0, 0, 2, 1}));
  assert(SetViewportOrgEx(a, 0, 0, NULL));
  assert(!SetPixelV(a, 1, 0, 0) && SelectClipRgn(a, 0) == 2 && GetPixel(a, 1, 0) == 255);
  // Rounding the three-pixel clip to two logical units must not expose pixel 3.
  assert(SaveDC(a) && ExcludeClipRect(a, 2, 0, 3, 1) == 3);
  assert(SetMapMode(a, 8) && SetViewportExtEx(a, 2, 1, NULL));
  assert(!RectVisible(a, &(Rect){1, 0, 2, 1}) && RectVisible(a, &(Rect){0, 0, 2, 1}));
  assert(RestoreDC(a, -1));
  assert(SetPixel(a, 2, 0, 128) == 128 && SelectClipRgn(a, out_mask) == 2);
  assert(BitBlt(a, 0, 0, 2, 1, a, 1, 0, SRCCOPY));
  assert(SelectClipRgn(a, 0) == 2 && !GetPixel(a, 0, 0) && GetPixel(a, 1, 0) == 128);
  assert(SelectClipRgn(a, out_mask) == 2 && TextOutA(a, 0, 0, " ", 1));
  assert(SelectClipRgn(a, 0) == 2 && !GetPixel(a, 0, 0) && GetPixel(a, 1, 0) == 0xffffff);
  assert(SetRectRgn(out_mask, 0, 0, 0, 0) && SelectClipRgn(a, out_mask) == 1);
  assert(FillRect(a, &(Rect){0, 0, 3, 2}, red));
  assert(SelectClipRgn(a, 0) == 2 && GetPixel(a, 1, 0) == 0xffffff);
  assert(IntersectClipRect(a, -2, 0, 3, 5) == 2 && IntersectClipRect(a, 1, 0, 4, 1) == 2);
  assert(!IntersectClipRect(a, INT32_MIN, 0, 0, 0) && GetClipRgn(a, out_mask) == 1);
  assert(GetRgnBox(out_mask, &bounds) == 2 && bounds.left == 1 && bounds.bottom == 1 && bounds.right == 3);
  assert(IntersectClipRect(a, 0, 0, 1, 1) == 1 && GetClipRgn(a, out_mask) == 1);
  assert(GetRgnBox(out_mask, &bounds) == 1 && !bounds.left && !bounds.right);
  assert(IntersectClipRect(a, 0, 0, 3, 2) == 1 && SelectClipRgn(a, 0) == 2);
  assert(IntersectClipRect(a, 3, 2, 0, 0) == 2);
  assert(IntersectClipRect(a, 2, 0, 1, 2) == 2);
  assert(IntersectClipRect(a, 0, 2, 3, 1) == 2);
  assert(FillRect(a, &(Rect){0, 0, 3, 2}, red));
  assert(SelectClipRgn(a, 0) == 2 && GetPixel(a, 1, 1) == 255);
  assert(GetPixel(a, 0, 1) == 0 && GetPixel(a, 1, 0) == 0xffffff);
  assert(IntersectClipRect(a, 2, 2, 2, 0) == 1 && SelectClipRgn(a, 0) == 2);
  assert(DeleteObject(out_mask));
  assert(FillRect(a, &(Rect){-1, -1, 5, 5}, red));
  assert(GetPixel(a, 0, 0) == 255 && GetPixel(a, 3, 1) == UINT32_MAX);
  assert(SetPixel(a, 2, 1, 0xff0000) == 0xff0000);
  Header info = {.size = 40, .width = 3, .height = 2, .planes = 1, .depth = 24};
  unsigned char data[24] = {0};
  assert(GetDIBits(a, small, 0, 2, data, &info, 0) == 2);
  assert(!memcmp(
      data, (unsigned char[]){0, 0, 255, 0, 0, 255, 255, 0, 0, 0, 0, 0}, 12));
  void *bits;
  info.depth = 32;
  Handle dib = CreateDIBSection(0, &info, 0, &bits, 0, 0);
  assert(dib && bits);
  DibInfo desc;
  // RT_BITMAP is a DIB without the file header. Check the packed row
  // order, preserved high bytes, scaling and truncated input rejection.
  struct {
    Header header;
    Color px[4];
  } resource = {{.size = 40, .width = 2, .height = 2, .planes = 1, .depth = 32},
                {0x00112233, 0x40102030, 0xff00c0de, 0x80404040}};
  Handle loaded = wxe_resource_bitmap((const uint8_t *)&resource, sizeof resource, 0, 0, 0x2000);
  assert(loaded && GetObjectW(loaded, sizeof(desc), &desc) == sizeof(desc) &&
         !memcmp(desc.bitmap.bits, resource.px, sizeof resource.px));
  assert(DeleteObject(loaded));
  assert(!wxe_resource_bitmap((const uint8_t *)&resource, sizeof resource - 1, 0, 0, 0));
  resource.header.height = -2;
  loaded = wxe_resource_bitmap((const uint8_t *)&resource, sizeof resource, 4, 4, 0);
  assert(loaded && row(&object(loaded)->image, 0)[1] == resource.px[0] &&
         row(&object(loaded)->image, 3)[3] == resource.px[3]);
  assert(DeleteObject(loaded));
  resource.header.height = 1;
  resource.header.depth = 24;
  resource.header.width = 1;
  loaded = wxe_resource_bitmap((const uint8_t *)&resource, 44, 0, 0, 0x2020);
  assert(loaded && row(&object(loaded)->image, 0)[0] == 0x112233 && DeleteObject(loaded));
  resource.header.width = 2;
  resource.header.used = 2;
  for (int depth = 1; depth <= 8; depth = depth == 1 ? 4 : depth * 2) {
    resource.header.depth = depth;
    resource.px[2] = 1u << (8 - depth);
    loaded = wxe_resource_bitmap((const uint8_t *)&resource, 52, 0, 0, 0x2020);
    assert(loaded && row(&object(loaded)->image, 0)[0] == 0x332211 &&
           row(&object(loaded)->image, 0)[1] == 0x112233 && DeleteObject(loaded));
  }
  resource.px[2] = 2;
  assert(!wxe_resource_bitmap((const uint8_t *)&resource, 52, 0, 0, 0));
  assert(GetObjectW(small, sizeof(desc), &desc) == 32 && !desc.bitmap.bits &&
         desc.bitmap.width == 3 && desc.bitmap.height == 2 && desc.bitmap.stride == 12);
  assert(GetObjectA(dib, 32, &desc) == 32 && desc.bitmap.bits == bits);
  assert(GetObjectW(dib, sizeof(desc), &desc) == 104 && desc.info.bytes == 24 &&
         desc.bitmap.bits == bits && !desc.offset && !desc.section);
  void *shared;
  assert(!CreateDIBSection(0, &info, 0, &shared, 17, 65537) && !shared);
  assert(!CreateDIBSection(0, &info, 0, &shared, 17, 65548) && !shared && !mapped);
  Handle section = CreateDIBSection(0, &info, 0, &shared, 17, 65540);
  assert(section && mapped && shared == section_pixels + 1);
  assert(GetObjectW(section, sizeof(desc), &desc) == sizeof(desc) &&
         desc.section == 17 && desc.offset == 65540 && desc.bitmap.bits == shared);
  Handle previous = SelectObject(b, section);
  assert(previous && !DeleteObject(section) && mapped);
  assert(SetPixel(b, 1, 1, 255) == 255 && (section_pixels[2] & 0xffffff) == 0xff0000);
  assert(SelectObject(b, previous) == section && DeleteObject(section) && !mapped);
  Handle pen = CreatePen(2, 1, 0x3498ab);
  unsigned fields[4];
  assert(GetObjectW(pen, 16, fields) == 16 && fields[0] == 2 && fields[1] == 1 &&
         fields[3] == 0x3498ab && DeleteObject(pen) && !GetObjectW(pen, 0, NULL));
  assert(GetObjectA(red, 16, fields) == 16 && fields[1] == 255);
  assert(GetObjectW(GetStockObject(5), 16, fields) == 16 && fields[0] == 1);
  Handle b0 = SelectObject(b, dib);
  // An unscaled 32-bit transfer preserves coverage and clips the source
  // origin. Exercise both scanline orders against a bottom-up target.
  Color packed[] = {1, 0x7f223344, 3, 4, 5, 0x80667788};
  Color *dest = bits;
  assert(StretchDIBits(b, -1, 0, 3, 2, 0, 0, 3, 2, packed, &info, 0, SRCCOPY) == 2);
  assert(dest[0] == packed[1] && dest[1] == packed[2] &&
         dest[3] == packed[4] && dest[4] == packed[5]);
  info.height = -2;
  assert(StretchDIBits(b, 1, 0, 2, 2, 1, 0, 2, 2, packed, &info, 0, SRCCOPY) == 2);
  assert(dest[0] == packed[1] && dest[1] == packed[4] && dest[2] == packed[5] &&
         dest[4] == packed[1] && dest[5] == packed[2]);
  info.height = 2;
  // BI_RGB surfaces can be reused as textures. A solid RGB brush must
  // leave the caller's coverage byte intact, including in bottom-up DIBs.
  Color *line = row(&object(dib)->image, 0);
  line[0] = 0xffdedede;
  line[1] = 0x80000000;
  line[2] = 0xffdedede;
  assert(IntersectClipRect(b, 2, 1, 0, 0) == 2);
  assert(FillRect(b, &(Rect){0, 0, 3, 2}, red));
  assert(line[0] == 0xffff0000 && line[1] == 0x80ff0000 && line[2] == 0xffdedede);
  assert(SelectClipRgn(b, 0) == 2);
  info.depth = 24;
  assert(SetDIBits(b, dib, 0, 2, data, &info, 0) == 2);
  assert(((Color *)bits)[2] == 255 && GetPixel(b, 2, 1) == 0xff0000);
  assert(SetDIBits(b, dib, 1, 2, data, &info, 0) == 0);
  assert(StretchBlt(window, -1, 0, 6, 4, b, 0, 0, 3, 2, SRCCOPY));
  assert(GetPixel(window, 3, 2) == 0xff0000);
  assert(frames == 0 && EndPaint(42, &ps) && frames == 1);
  assert(GdiFlush() && frames == 1);
  Paint child;
  assert(BeginPaint(child_dc_id, &child) == child_dc_id);
  assert(GetDeviceCaps(child.dc, 88) == 144);
  assert(SetPixel(child.dc, 0, 0, 255) == 255);
  assert(EndPaint(child_dc_id, &child) && child_frames == 1 && frames == 1);
  assert(ReleaseDC(child_dc_id, child.dc) && child_frames == 1);
  wxe_gdi_destroy(child_dc_id);
  assert(!BeginPaint(child_dc_id + 1, &child));
  assert(BitBlt(b, 1, 0, 2, 2, b, 0, 0, SRCCOPY));
  assert(GetPixel(b, 2, 1) == 255);
  assert(BitBlt(a, -1, 0, 3, 2, a, 0, 0, SRCCOPY));
  assert(GetPixel(a, 1, 1) == 0xff0000);
  assert(AlphaBlend(a, 1, 1, 1, 1, b, 0, 0, 1, 1, 128 << 16));
  assert(GetPixel(a, 1, 1) == 0x7f0080);
  assert(!BitBlt(b, 0, 0, 1, 1, a, 0, 0, 0));
  assert(SelectObject(a, a0) == small && SelectObject(b, b0) == dib);
  assert(DeleteObject(dib) && !DeleteObject(dib));
  assert(DeleteObject(small) && DeleteObject(red));
  assert(DeleteDC(a) && DeleteDC(b) && !DeleteDC(a));
  assert(pixels == 24);
  visible = 43;
  assert(BeginPaint(43, &ps) == 43 && GetPixel(43, 3, 2) == 0x112233);
  assert(pixels == 48 && !context(42));
  assert(SetDCBrushColor(43, 0x123456) == 0xffffff);
  assert(SetDCPenColor(43, 0x334455) == 0);
  assert(GetDCBrushColor(43) == 0x123456 && GetDCPenColor(43) == 0x334455);
  assert(GetDCBrushColor(0) == UINT32_MAX && GetDCPenColor(0) == UINT32_MAX);
  assert(FillRect(43, &(Rect){0, 0, 2, 2}, GetStockObject(18)));
  assert(GetPixel(43, 0, 0) == 0x123456);
  sibling = 42;
  assert(BeginPaint(42, &ps) == 42 && !context(44));
  assert(SetPixel(42, 0, 0, 255) == 255);
  assert(GdiFlush() && frames == 3);
  assert(GdiFlush() && frames == 3);
  sibling = 0;
  wxe_gdi_destroy(43);
  visible = 42;
  assert(pixels == 24 && GetPixel(42, 3, 2) == 0xff0000);
  wxe_gdi_destroy(42);
  LogicalFont lf = {.height = -17, .weight = 600, .face = u"Test"};
  Handle wide_font = CreateFontIndirectW(&lf);
  unsigned char narrow[60];
  assert(wide_font && GetObjectA(wide_font, 60, narrow) == 60);
  Handle ansi_font = CreateFontIndirectA(narrow);
  assert(ansi_font && GetObjectW(ansi_font, sizeof lf, &lf) == sizeof lf);
  assert(lf.height == -17 && lf.weight == 600 && lf.face[0] == 'T');
  assert(DeleteObject(ansi_font) && DeleteObject(wide_font));
  assert(!pixels);
}
