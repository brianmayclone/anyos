// SPDX-License-Identifier: MIT
// Software GDI for the WXE single-UI-thread profile. Runs entirely inside
// the PE, including access to caller buffers. Only a completed window image
// is handed to the native host through the existing checked DIB service.
#include "font.h"
#include <stddef.h>
#include <stdint.h>

#ifndef WXE_HOST_TEST
#define EXPORT __declspec(dllexport)
#define IMPORT __declspec(dllimport)
#else
#define EXPORT
#define IMPORT
#endif
typedef uint32_t Color;
typedef uintptr_t Handle;
typedef struct {
  int x, y;
} Point;
typedef struct {
  int left, top, right, bottom;
} Rect;
typedef struct {
  Handle dc;
  int erase;
  Rect rect;
  int restore, inc_update;
  uint8_t reserved[32];
} Paint;
typedef struct {
  uint32_t size;
  int width, height;
  uint16_t planes, depth;
  uint32_t compression, bytes;
  int xppm, yppm;
  uint32_t used, important;
} Header;
_Static_assert(sizeof(Paint) == 72 && sizeof(Header) == 40, "Win64 ABI");

IMPORT Handle GetProcessHeap(void);
IMPORT void *HeapAlloc(Handle, unsigned, size_t);
IMPORT int HeapFree(Handle, unsigned, void *);
IMPORT Handle GetDC(Handle);
IMPORT int WxeGetDisplayCaps(int);
IMPORT int GetClientRect(Handle, Rect *);
IMPORT int SetDIBitsToDevice(Handle, int, int, unsigned, unsigned, int, int,
                             unsigned, unsigned, const void *, const Header *,
                             unsigned);

enum { NONE, PEN, BRUSH, BITMAP, FONT };
enum {
  BLACK_PEN = 7,
  WHITE_BRUSH = 0,
  DEFAULT_FONT = 13,
  DEFAULT_BITMAP = 21,
  STOCK = 22,
  OBJECTS = 1024,
  DCS = 128,
  MAX_EDGE = 8192,
  MAX_PIXELS = 64 * 1024 * 1024
};
typedef struct {
  Color *bits;
  int w, h, bottom_up;
} Image;
typedef struct {
  unsigned kind, refs;
  Handle id;
  Color color;
  int style, width;
  Image image;
} Object;
typedef struct {
  Handle id;
  Object *selected[5];
  Point pos, brush_origin;
  int bk_mode, rop, stretch, screen;
  Color text, background;
} Context;

static Object objects[OBJECTS];
static Context contexts[DCS], display;
static Object backing;
static unsigned generation, pixels;
static int dirty;

static Color swap_rb(Color v) {
  return ((v & 255) << 16) | (v & 0xFF00) | ((v >> 16) & 255);
}
static int min_i(int a, int b) { return a < b ? a : b; }
static int max_i(int a, int b) { return a > b ? a : b; }
static int limited(int x) { return x >= -65536 && x <= 65536; }

static Object *object(Handle id) {
  Object *p = &objects[id % OBJECTS];
  return p->kind && p->id == id ? p : NULL;
}
static Object *make(unsigned kind) {
  for (int i = STOCK; i < OBJECTS; i++) {
    Object *o = &objects[i];
    if (o->kind)
      continue;
    *o = (Object){.kind = kind,
                  .id = 0x10000000u | ((++generation & 0xffffu) << 10) |
                        (unsigned)i};
    return o;
  }
  return NULL;
}
static Object *stock(unsigned n) {
  static const Color shades[] = {0xffffff, 0xc0c0c0, 0x808080, 0x404040, 0,
                                 0,        0xffffff, 0,        0};
  if (n >= STOCK || n == 9 || n == 15)
    return NULL;
  Object *o = &objects[n];
  if (!o->kind) {
    o->id = 0x10000000u + n;
    o->kind = n <= 5 || n == 18     ? BRUSH
              : n <= 8 || n == 19   ? PEN
              : n == DEFAULT_BITMAP ? BITMAP
                                    : FONT;
    o->color = n <= 8 ? shades[n] : 0;
    o->style = (n == 5 || n == 8) ? 5 : 0;
    o->width = 1;
  }
  return o;
}
EXPORT Handle GetStockObject(int index) {
  Object *o = (unsigned)index <= 19 ? stock(index) : NULL;
  return o ? o->id : 0;
}
static int allocate(Image *im, int w, int h, int bottom_up) {
  if (w < 1 || h < 1 || w > MAX_EDGE || h > MAX_EDGE ||
      (unsigned)(w * h) > MAX_PIXELS - pixels)
    return 0;
  Color *ptr = HeapAlloc(GetProcessHeap(), 8, (size_t)w * h * 4);
  if (!ptr)
    return 0;
  pixels += w * h;
  *im = (Image){ptr, w, h, bottom_up};
  return 1;
}
static void release(Image *im) {
  if (im->bits) {
    pixels -= im->w * im->h;
    HeapFree(GetProcessHeap(), 0, im->bits);
    *im = (Image){0};
  }
}
static void select_into(Context *d, Object *o) {
  Object **slot = &d->selected[o->kind];
  if (*slot)
    (*slot)->refs--;
  *slot = o;
  o->refs++;
}
static void initialize(Context *d, Handle id, Object *bm) {
  *d = (Context){
      .id = id, .bk_mode = 2, .rop = 13, .stretch = 3, .background = 0xffffff};
  select_into(d, stock(WHITE_BRUSH));
  select_into(d, stock(BLACK_PEN));
  select_into(d, stock(DEFAULT_FONT));
  select_into(d, bm);
}
static Context *context(Handle id) {
  if (!id)
    return NULL;
  if (id == display.id)
    return &display;
  Context *d = &contexts[id % DCS];
  if (d->id == id)
    return d;
  if (display.id || id != GetDC(0))
    return NULL;
  Rect r;
  if (!GetClientRect(id, &r) || !allocate(&backing.image, r.right, r.bottom, 0))
    return NULL;
  backing.kind = BITMAP;
  initialize(&display, id, &backing);
  return &display;
}
static Image *image(Context *d) {
  if (!d)
    return NULL;
  if (d->screen)
    return image(context(GetDC(0)));
  Image *im = &d->selected[BITMAP]->image;
  return im->bits ? im : NULL;
}
static Color *row(const Image *im, int y) {
  return im->bits + (im->bottom_up ? im->h - y - 1 : y) * im->w;
}
static void changed(Context *d) {
  if (d && (d == &display || d->screen))
    dirty = 1;
}
EXPORT int GdiFlush(void) {
  if (!dirty)
    return 1;
  Image *im = &backing.image;
  Header info = {
      .size = 40, .width = im->w, .height = -im->h, .planes = 1, .depth = 32};
  if (SetDIBitsToDevice(display.id, 0, 0, im->w, im->h, 0, 0, 0, im->h,
                        im->bits, &info, 0) != im->h)
    return 0;
  dirty = 0;
  return 1;
}
EXPORT Handle BeginPaint(Handle window, Paint *ps) {
  if (!ps || !window)
    return 0;
  *ps = (Paint){0};
  Handle id = GetDC(window);
  if (!id || !context(id) || !GetClientRect(window, &ps->rect))
    return 0;
  return ps->dc = id;
}
EXPORT int EndPaint(Handle window, const Paint *ps) {
  return ps && window && ps->dc == display.id && GetDC(window) == ps->dc &&
         GdiFlush();
}
EXPORT int ReleaseDC(Handle window, Handle id) {
  return id && GetDC(window) == id && GdiFlush();
}
EXPORT int GetDeviceCaps(Handle id, int index) {
  // Querying monitor DPI before CreateWindow must not allocate a bitmap.
  if (!id || (id != GetDC(0) && contexts[id % DCS].id != id))
    return 0;
  return WxeGetDisplayCaps(index);
}

// WXE presents one logical monitor per desktop. Use the same DPI policy
// and dimensions as GetDeviceCaps, including before the first window.
typedef struct {
  uint32_t size;
  Rect monitor, work;
  uint32_t flags;
} MonitorInfo;
typedef int (*MonitorProc)(Handle, Handle, const Rect *, intptr_t);

static Rect screen_rect(void) {
  return (Rect){0, 0, WxeGetDisplayCaps(8), WxeGetDisplayCaps(10)};
}
EXPORT int EnumDisplayMonitors(Handle dc, const Rect *clip, MonitorProc callback,
                               intptr_t data) {
  if (!callback || (dc && dc != GetDC(0)))
    return 0;
  Rect r = screen_rect();
  if (clip) {
    r.left = max_i(r.left, clip->left);
    r.top = max_i(r.top, clip->top);
    r.right = min_i(r.right, clip->right);
    r.bottom = min_i(r.bottom, clip->bottom);
  }
  if (r.left >= r.right || r.top >= r.bottom)
    return 1;
  return callback(1, dc, &r, data);
}
static int monitor_info(Handle monitor, MonitorInfo *info, int wide) {
  if (monitor != 1 || !info)
    return 0;
  unsigned extra = wide ? 64 : 32;
  if (info->size != sizeof(*info) && info->size != sizeof(*info) + extra)
    return 0;
  info->work = info->monitor = screen_rect();
  info->flags = 1; // MONITORINFOF_PRIMARY
  if (info->size > sizeof(*info)) {
    const char name[] = "\\\\.\\DISPLAY1";
    for (unsigned i = 0; i < sizeof(name); ++i) {
      if (wide)
        ((uint16_t *)(info + 1))[i] = name[i];
      else
        ((char *)(info + 1))[i] = name[i];
    }
  }
  return 1;
}
EXPORT int GetMonitorInfoA(Handle monitor, MonitorInfo *info) {
  return monitor_info(monitor, info, 0);
}
EXPORT int GetMonitorInfoW(Handle monitor, MonitorInfo *info) {
  return monitor_info(monitor, info, 1);
}
EXPORT Handle MonitorFromPoint(Point pt, unsigned flags) {
  Rect r = screen_rect();
  return (pt.x >= 0 && pt.y >= 0 && pt.x < r.right && pt.y < r.bottom)
      || flags == 1 || flags == 2;
}
EXPORT Handle MonitorFromWindow(Handle window, unsigned flags) {
  return window == 1 || (window && GetDC(window)) || flags == 1 || flags == 2;
}
EXPORT Handle CreateCompatibleDC(Handle source) {
  if (source && source != GetDC(0) && !context(source))
    return 0;
  for (unsigned i = 0; i < DCS; i++) {
    if (contexts[i].id)
      continue;
    Handle id = 0x20000000u | ((++generation & 0xffffu) << 7) | i;
    initialize(&contexts[i], id, stock(DEFAULT_BITMAP));
    return id;
  }
  return 0;
}
// A DISPLAY DC has independent drawing state but shares the window surface.
// The display capabilities are available before the first window exists.
static Handle display_dc(const void *name, int wide) {
  const char expected[] = "DISPLAY";
  if (!name || !GetDC(0))
    return 0;
  for (size_t i = 0; i < sizeof(expected); ++i) {
    unsigned ch = wide ? ((const uint16_t *)name)[i] : ((const uint8_t *)name)[i];
    if (ch >= 'a' && ch <= 'z')
      ch -= 'a' - 'A';
    if (ch != (unsigned)expected[i])
      return 0;
  }
  Handle id = CreateCompatibleDC(0);
  if (id)
    contexts[id % DCS].screen = 1;
  return id;
}
EXPORT Handle CreateDCA(const char *driver, const char *device, const char *output,
                        const void *mode) {
  return device || output || mode ? 0 : display_dc(driver, 0);
}
EXPORT Handle CreateDCW(const uint16_t *driver, const uint16_t *device,
                        const uint16_t *output, const void *mode) {
  return device || output || mode ? 0 : display_dc(driver, 1);
}
EXPORT int DeleteDC(Handle id) {
  Context *d = context(id);
  if (!d || d == &display)
    return 0;
  for (unsigned i = PEN; i <= FONT; i++)
    d->selected[i]->refs--;
  d->id = 0;
  return 1;
}
EXPORT int DeleteObject(Handle id) {
  Object *o = object(id);
  if (!o || o->refs || o < objects + STOCK)
    return 0;
  release(&o->image);
  o->kind = NONE;
  return 1;
}
EXPORT Handle SelectObject(Handle id, Handle obj) {
  Context *d = context(id);
  Object *o = object(obj);
  if (!o || !d)
    return 0;
  Object *old = d->selected[o->kind];
  if (o->kind == BITMAP &&
      (d == &display || d->screen || (o != stock(DEFAULT_BITMAP) && o->refs && o != old)))
    return 0;
  select_into(d, o);
  return old->id;
}
static Handle bitmap(int w, int h, int bottom_up) {
  Object *o = make(BITMAP);
  if (!o)
    return 0;
  if (!allocate(&o->image, w, h, bottom_up)) {
    o->kind = NONE;
    return 0;
  }
  return o->id;
}
EXPORT Handle CreateCompatibleBitmap(Handle id, int w, int h) {
  return context(id) ? bitmap(w, h, 0) : 0;
}
static int valid_dib(const Header *h) {
  return h && h->size >= 40 && h->width > 0 && h->width <= MAX_EDGE &&
         h->height && h->height >= -MAX_EDGE && h->height <= MAX_EDGE &&
         h->planes == 1 && (h->depth == 32 || h->depth == 24) &&
         h->compression == 0;
}
EXPORT Handle CreateDIBSection(Handle id, const Header *h, unsigned usage,
                               void **out, Handle mapping, unsigned offset) {
  if (!out)
    return 0;
  *out = NULL;
  if ((id && !context(id)) || !valid_dib(h) || h->depth != 32 || usage ||
      mapping || offset)
    return 0;
  Handle result =
      bitmap(h->width, h->height < 0 ? -h->height : h->height, h->height > 0);
  if (result)
    *out = object(result)->image.bits;
  return result;
}
static int transfer(Handle bm, unsigned start, unsigned count, void *data,
                    Header *h, unsigned usage, int write) {
  Object *o = object(bm);
  if (!o || o->kind != BITMAP || !o->image.bits || !h || h->size < 40 || usage)
    return 0;
  Image *im = &o->image;
  if (!write && !data) {
    *h = (Header){.size = 40,
                  .width = im->w,
                  .height = im->h,
                  .planes = 1,
                  .depth = 32,
                  .bytes = (uint32_t)(im->w * im->h * 4)};
    return im->h;
  }
  if (!data || !valid_dib(h) || h->width != im->w ||
      (h->height < 0 ? -h->height : h->height) != im->h ||
      start >= (unsigned)im->h || count > (unsigned)im->h - start)
    return 0;
  int n = h->depth / 8, stride = (im->w * n + 3) & ~3;
  for (unsigned i = 0; i < count; i++) {
    uint8_t *p = (uint8_t *)data + i * stride;
    Color *line = row(im, h->height < 0 ? (int)(start + i)
                                        : im->h - 1 - (int)(start + i));
    for (int x = 0; x < im->w; x++, p += n) {
      if (write) {
        line[x] =
            p[0] | p[1] << 8 | p[2] << 16 | (n == 4 ? (Color)p[3] << 24 : 0);
      } else {
        p[0] = line[x];
        p[1] = line[x] >> 8;
        p[2] = line[x] >> 16;
        if (n == 4)
          p[3] = line[x] >> 24;
      }
    }
    if (!write)
      for (int j = im->w * n; j < stride; j++)
        *p++ = 0;
  }
  return (int)count;
}
EXPORT int GetDIBits(Handle dc, Handle bm, unsigned start, unsigned count,
                     void *bits, Header *h, unsigned usage) {
  return context(dc) ? transfer(bm, start, count, bits, h, usage, 0) : 0;
}
EXPORT int SetDIBits(Handle dc, Handle bm, unsigned start, unsigned count,
                     const void *bits, const Header *h, unsigned usage) {
  return context(dc)
             ? transfer(bm, start, count, (void *)bits, (Header *)h, usage, 1)
             : 0;
}

enum { SRCCOPY = 0x00CC0020 };
static Color blend(Color source, Color dest, unsigned alpha, unsigned premult) {
  unsigned coverage = premult ? ((source >> 24) * alpha + 127) / 255 : alpha;
  unsigned result = 0;
  for (int bit = 0; bit < 24; bit += 8) {
    unsigned a = (source >> bit) & 255, b = (dest >> bit) & 255;
    unsigned c = (a * alpha + b * (255 - coverage) + 127) / 255;
    result |= (c > 255 ? 255 : c) << bit;
  }
  return result;
}
// Clip in destination space. Keep the original transform so a partially
// visible stretch has exactly the same sampling origin as an unclipped one.
static int copy(Handle id, int dx, int dy, int dw, int dh, Handle src, int sx,
                int sy, int sw, int sh, int alpha, int premult) {
  Context *d = context(id);
  Image *target = image(d), *source = image(context(src));
  if (!target || !source || dw <= 0 || dh <= 0 || sw <= 0 || sh <= 0 ||
      !limited(dx) || !limited(dy) || !limited(sx) || !limited(sy) ||
      !limited(dw) || !limited(dh) || !limited(sw) || !limited(sh))
    return 0;
  int x0 = max_i(0, dx), x1 = min_i(target->w, dx + dw);
  int y0 = max_i(0, dy), y1 = min_i(target->h, dy + dh);
  if (x1 <= x0 || y1 <= y0)
    return 1;
  Image temp = {0};
  if (target == source) {
    // A self-blit can cover pixels we have not read yet.
    if (!allocate(&temp, source->w, source->h, source->bottom_up))
      return 0;
    for (int p = 0; p < source->w * source->h; p++)
      temp.bits[p] = source->bits[p];
    source = &temp;
  }
  for (int y = y0; y < y1; y++) {
    int v = sy + (int)((int64_t)(y - dy) * sh / dh);
    if ((unsigned)v >= (unsigned)source->h)
      continue;
    Color *to = row(target, y), *from = row(source, v);
    if (alpha < 0 && sw == dw) {
      int end = min_i(x1, dx + source->w - sx);
      for (int x = max_i(x0, dx - sx); x < end; x++)
        to[x] = from[x - dx + sx];
    } else {
      for (int x = x0; x < x1; x++) {
        int u = sx + (int)((int64_t)(x - dx) * sw / dw);
        if ((unsigned)u < (unsigned)source->w)
          to[x] = alpha < 0 ? from[u]
                            : blend(from[u], to[x], (unsigned)alpha, premult);
      }
    }
  }
  release(&temp);
  changed(d);
  return 1;
}
EXPORT int BitBlt(Handle d, int x, int y, int w, int h, Handle s, int sx,
                  int sy, unsigned op) {
  return op == SRCCOPY && copy(d, x, y, w, h, s, sx, sy, w, h, -1, 0);
}
EXPORT int StretchBlt(Handle d, int x, int y, int w, int h, Handle s, int sx,
                      int sy, int sw, int sh, unsigned op) {
  return op == SRCCOPY && copy(d, x, y, w, h, s, sx, sy, sw, sh, -1, 0);
}
EXPORT int AlphaBlend(Handle d, int x, int y, int w, int h, Handle s, int sx,
                      int sy, int sw, int sh, unsigned flags) {
  return !(flags & 0xfe00ffffu) && copy(d, x, y, w, h, s, sx, sy, sw, sh,
                                        (flags >> 16) & 255, flags >> 24);
}
EXPORT int SetStretchBltMode(Handle id, int mode) {
  Context *d = context(id);
  if (!d || mode < 1 || mode > 4)
    return 0;
  int old = d->stretch;
  d->stretch = mode;
  return old;
}
EXPORT int SetBrushOrgEx(Handle id, int x, int y, Point *old) {
  Context *d = context(id);
  if (!d)
    return 0;
  if (old)
    *old = d->brush_origin;
  d->brush_origin = (Point){x, y};
  return 1;
}
EXPORT Handle CreateSolidBrush(Color value) {
  Object *o = make(BRUSH);
  if (!o)
    return 0;
  o->color = swap_rb(value);
  return o->id;
}
EXPORT Handle CreatePen(int style, int width, Color value) {
  if (style < 0 || style > 5 || width < 0 || width > 512)
    return 0;
  Object *o = make(PEN);
  if (!o)
    return 0;
  o->color = swap_rb(value);
  o->width = max_i(width, 1);
  o->style = style;
  return o->id;
}
static void fill(Image *im, int l, int t, int r, int b, Color color) {
  l = max_i(l, 0);
  t = max_i(t, 0);
  r = min_i(r, im->w);
  b = min_i(b, im->h);
  for (int y = t; y < b; y++) {
    Color *line = row(im, y);
    for (int x = l; x < r; x++)
      line[x] = color;
  }
}
EXPORT int FillRect(Handle id, const Rect *r, Handle brush) {
  Context *d = context(id);
  Image *im = image(d);
  Object *b = object(brush);
  if (!im || !r || !b || b->kind != BRUSH)
    return 0;
  if (b->style != 5)
    fill(im, r->left, r->top, r->right, r->bottom, b->color);
  changed(d);
  return 1;
}
EXPORT int FrameRect(Handle id, const Rect *r, Handle brush) {
  Context *d = context(id);
  Image *im = image(d);
  Object *b = object(brush);
  if (!im || !r || !b || b->kind != BRUSH || r->left >= r->right ||
      r->top >= r->bottom)
    return 0;
  if (b->style == 5)
    return 1;
  fill(im, r->left, r->top, r->right, r->top + 1, b->color);
  fill(im, r->left, r->bottom - 1, r->right, r->bottom, b->color);
  fill(im, r->left, r->top, r->left + 1, r->bottom, b->color);
  fill(im, r->right - 1, r->top, r->right, r->bottom, b->color);
  changed(d);
  return 1;
}
static Color *pixel(Image *im, int x, int y) {
  return im && (unsigned)x < (unsigned)im->w && (unsigned)y < (unsigned)im->h
             ? row(im, y) + x
             : NULL;
}
EXPORT Color GetPixel(Handle id, int x, int y) {
  Color *p = pixel(image(context(id)), x, y);
  return p ? swap_rb(*p) : UINT32_MAX;
}
EXPORT Color SetPixel(Handle id, int x, int y, Color color) {
  Context *d = context(id);
  Color *p = pixel(image(d), x, y);
  if (!p)
    return UINT32_MAX;
  *p = swap_rb(color);
  changed(d);
  return color & 0xffffff;
}
EXPORT int SetROP2(Handle id, int mode) {
  Context *d = context(id);
  if (!d || (mode != 13 && mode != 6 && mode != 7))
    return 0;
  int old = d->rop;
  d->rop = mode;
  return old;
}
EXPORT int MoveToEx(Handle id, int x, int y, Point *prev) {
  Context *d = context(id);
  if (!d)
    return 0;
  if (prev)
    *prev = d->pos;
  d->pos = (Point){x, y};
  return 1;
}
static void stroke(Context *d, Image *im, Point a, Point b) {
  Object *pen = d->selected[PEN];
  if (pen->style == 5)
    return;
  const int sx = a.x < b.x ? 1 : -1, sy = a.y < b.y ? 1 : -1;
  const int dx = (b.x - a.x) * sx, dy = (a.y - b.y) * sy;
  int error = dx + dy;
  const unsigned pattern[] = {255, 0x3f, 0x55, 0x17, 0x57};
  unsigned i = 0;
  while (a.x != b.x || a.y != b.y) {
    if (pattern[pen->style] & (1u << (i++ & 7))) {
      int l = a.x - pen->width / 2, t = a.y - pen->width / 2;
      for (int y = max_i(t, 0); y < min_i(t + pen->width, im->h); y++) {
        Color *line = row(im, y);
        for (int x = max_i(l, 0); x < min_i(l + pen->width, im->w); x++) {
          if (d->rop == 6)
            line[x] ^= 0xffffff;
          else if (d->rop == 7)
            line[x] ^= pen->color;
          else
            line[x] = pen->color;
        }
      }
    }
    int e = 2 * error;
    if (e >= dy) {
      error += dy;
      a.x += sx;
    }
    if (e <= dx) {
      error += dx;
      a.y += sy;
    }
  }
}
EXPORT int LineTo(Handle id, int x, int y) {
  Context *d = context(id);
  Image *im = image(d);
  if (!im || !limited(d->pos.x) || !limited(d->pos.y) || !limited(x) ||
      !limited(y))
    return 0;
  Point end = {x, y};
  stroke(d, im, d->pos, end);
  d->pos = end;
  changed(d);
  return 1;
}
EXPORT int Rectangle(Handle id, int l, int t, int r, int b) {
  Context *d = context(id);
  Image *im = image(d);
  if (!im || l >= r || t >= b || !limited(l) || !limited(t) || !limited(r) ||
      !limited(b))
    return 0;
  Object *brush = d->selected[BRUSH];
  if (brush->style != 5)
    fill(im, l, t, r, b, brush->color);
  Point corners[] = {{l, t}, {r - 1, t}, {r - 1, b - 1}, {l, b - 1}};
  for (int i = 0; i < 4; i++)
    stroke(d, im, corners[i], corners[(i + 1) % 4]);
  changed(d);
  return 1;
}

EXPORT Color SetTextColor(Handle id, Color value) {
  Context *d = context(id);
  if (!d)
    return UINT32_MAX;
  Color old = d->text;
  d->text = swap_rb(value);
  return swap_rb(old);
}
EXPORT Color SetBkColor(Handle id, Color value) {
  Context *d = context(id);
  if (!d)
    return UINT32_MAX;
  Color old = d->background;
  d->background = swap_rb(value);
  return swap_rb(old);
}
EXPORT int SetBkMode(Handle id, int mode) {
  Context *d = context(id);
  if (!d || (mode != 1 && mode != 2))
    return 0;
  int old = d->bk_mode;
  d->bk_mode = mode;
  return old;
}
// Default bitmap font, single-line text, clipped to both the format
// rectangle and the selected bitmap. Unicode outside ASCII uses '?'.
static int textout(Handle id, int x, int y, const void *s, int wide, int count,
                   Rect *box, unsigned flags) {
  Context *d = context(id);
  Image *im = image(d);
  if (!im || !s || count < -1 || count > 65535)
    return 0;
  const uint16_t *ws = s;
  const uint8_t *bs = s;
  if (count == -1) {
    count = 0;
    while (count < 65535 && (wide ? ws[count] : bs[count]))
      count++;
  }
  Rect clip = {0, 0, im->w, im->h};
  if (box) {
    if (flags & 0x400) {
      box->right = box->left + count * 8;
      box->bottom = box->top + 16;
      return 16;
    }
    x = box->left;
    y = box->top;
    if (flags & 1)
      x += (box->right - x - count * 8) / 2;
    if (flags & 2)
      x = box->right - count * 8;
    if (flags & 4)
      y += (box->bottom - y - 16) / 2;
    if (flags & 8)
      y = box->bottom - 16;
    if (!(flags & 0x100)) {
      clip.left = max_i(clip.left, box->left);
      clip.right = min_i(clip.right, box->right);
      clip.top = max_i(clip.top, box->top);
      clip.bottom = min_i(clip.bottom, box->bottom);
    }
  }
  if (!limited(x) || !limited(y))
    return 0;
  for (int i = 0; i < count && x < clip.right; i++, x += 8) {
    unsigned c = wide ? ws[i] : bs[i];
    if (c < 32 || c > 126)
      c = '?';
    for (int p = max_i(y, clip.top); p < min_i(y + 16, clip.bottom); p++) {
      unsigned bits = glyphs[(c - 32) * 16 + (p - y)];
      Color *line = row(im, p);
      for (int q = max_i(x, clip.left); q < min_i(x + 8, clip.right); q++) {
        if (bits & (128u >> (q - x)))
          line[q] = d->text;
        else if (d->bk_mode == 2)
          line[q] = d->background;
      }
    }
  }
  changed(d);
  return 16;
}
EXPORT int DrawTextW(Handle id, const uint16_t *s, int n, Rect *r,
                     unsigned flags) {
  return r ? textout(id, 0, 0, s, 1, n, r, flags) : 0;
}
EXPORT int DrawTextA(Handle id, const char *s, int n, Rect *r, unsigned flags) {
  return r ? textout(id, 0, 0, s, 0, n, r, flags) : 0;
}
EXPORT int TextOutW(Handle id, int x, int y, const uint16_t *s, int n) {
  return n >= 0 && textout(id, x, y, s, 1, n, NULL, 0);
}
EXPORT int TextOutA(Handle id, int x, int y, const char *s, int n) {
  return n >= 0 && textout(id, x, y, s, 0, n, NULL, 0);
}
EXPORT int GetTextExtentPoint32W(Handle id, const void *s, int len, Point *p) {
  if (!context(id) || !p || len < 0 || len > 65535 || !s)
    return 0;
  *p = (Point){len * 8, 16};
  return 1;
}
EXPORT int GetTextExtentPoint32A(Handle id, const void *s, int len, Point *p) {
  return GetTextExtentPoint32W(id, s, len, p);
}
