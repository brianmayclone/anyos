// SPDX-License-Identifier: MIT
// Software GDI for WXE windows. Runs entirely inside
// the PE, including access to caller buffers. Only a completed window image
// is handed to the native host through the existing checked DIB service.
#include "win32/dib_mirror.h"
#include "graphics_stats.h"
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
#include "gdi_raster.h"
#include "gdi_record.h"
#include "win32/metafile/hooks.h"
#include "display_name.h"
typedef uintptr_t Handle;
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

IMPORT void *MapViewOfFile(Handle, unsigned, unsigned, unsigned, size_t);
IMPORT int UnmapViewOfFile(const void *);
IMPORT Handle GetProcessHeap(void);
IMPORT void SetLastError(unsigned);
IMPORT void *HeapAlloc(Handle, unsigned, size_t);
IMPORT int HeapFree(Handle, unsigned, void *);
IMPORT Handle WxeGetSurface(Handle);
int IsWindow(Handle);
IMPORT unsigned GetCurrentThreadId(void);
IMPORT int WxeControlPixels(Handle, unsigned, unsigned, const Color *);
IMPORT int WxeGetDisplayCaps(int, ...);
static uint32_t display_mode_cap(uint32_t cap, uint32_t value) { return (uint32_t)WxeGetDisplayCaps((int)cap, value); }
IMPORT int GetClientRect(Handle, Rect *);
IMPORT int SetDIBitsToDevice(Handle, int, int, unsigned, unsigned, int, int,
                             unsigned, unsigned, const void *, const Header *,
                             unsigned);

enum { NONE, PEN, BRUSH, BITMAP, FONT, PALETTE, REGION };
enum {
  BLACK_PEN = 7,
  WHITE_BRUSH = 0,
  DEFAULT_FONT = 13,
  DEFAULT_PALETTE = 15,
  DEFAULT_BITMAP = 21,
  STOCK = 22,
  OBJECTS = 4096, // a power of two, like DCS: handles hold the place in the table
  DCS = 1024,
  SURFACES = 1024, // windows of a process with a picture
  MAX_EDGE = 8192,
  MAX_PIXELS = 64 * 1024 * 1024
};
typedef struct {
  unsigned kind, refs;
  Handle id;
  Color color;
  int style, width, height, weight;
  uint8_t italic, underline, strikeout, charset;
  // Keep the requested font separately from the metrics used to paint it.
  int requested_height;
  uint8_t output, clip, quality, pitch;
  uint16_t face[32];
  Header dib;
  Handle section;
  unsigned offset;
  void *view;
  int monochrome;
  Point dimensions;
  Handle pattern_source;
  Rect bounds;
  Rect *parts;
  unsigned part_count;
  Color *entries;
  uint16_t entry_count;
  Image image;
  DibMirror mirror; // a section whose layout differs from the image
} Object;
typedef struct { float xx, xy, yx, yy, dx, dy; } World;
#include "clip_hole.h"
typedef struct {
  Handle id, target;
  Object *selected[REGION];
  Point pos, brush_origin;
  Point window_org, viewport_org, window_ext, viewport_ext;
  int mode, graphics;
  World world;
  Rect window_bounds, app_clip;
  ClipHole hole; // in the clip
  int shaped, clipped;
  int bk_mode, rop, stretch, screen, window, dirty;
  int fill_mode; // zero is ALTERNATE
  Color text, background, dc_brush, dc_pen;
  unsigned text_align;
  struct SavedDC *saved;
  Recorder *recorder; // set for a metafile, which has no pixels
} Context;

typedef struct SavedDC {
  Context state;
  int level;
} SavedDC;

static void release_selection(Context *d) {
  for (unsigned i = PEN; i <= PALETTE; ++i)
    __atomic_sub_fetch(&d->selected[i]->refs, 1, __ATOMIC_RELAXED);
}

static void discard_states(Context *d, int through) {
  while (d->saved && d->saved->level >= through) {
    SavedDC *frame = d->saved;
    d->saved = frame->state.saved;
    release_selection(&frame->state);
    HeapFree(GetProcessHeap(), 0, frame);
  }
}

// System brushes are shared stock objects. Keep their stable handles outside
// the pool for application objects and read the palette at paint time.
enum { SYS_BRUSH = 0x17000000, SYS_COLORS = 31 };
static Object objects[OBJECTS];
#define SYSTEM_BRUSH(i) [i] = {.kind = BRUSH, .id = SYS_BRUSH + i}
static Object system_brushes[SYS_COLORS] = {
    SYSTEM_BRUSH(0), SYSTEM_BRUSH(1), SYSTEM_BRUSH(2), SYSTEM_BRUSH(3),
    SYSTEM_BRUSH(4), SYSTEM_BRUSH(5), SYSTEM_BRUSH(6), SYSTEM_BRUSH(7),
    SYSTEM_BRUSH(8), SYSTEM_BRUSH(9), SYSTEM_BRUSH(10), SYSTEM_BRUSH(11),
    SYSTEM_BRUSH(12), SYSTEM_BRUSH(13), SYSTEM_BRUSH(14), SYSTEM_BRUSH(15),
    SYSTEM_BRUSH(16), SYSTEM_BRUSH(17), SYSTEM_BRUSH(18), SYSTEM_BRUSH(19),
    SYSTEM_BRUSH(20), SYSTEM_BRUSH(21), SYSTEM_BRUSH(22), SYSTEM_BRUSH(23),
    SYSTEM_BRUSH(24), SYSTEM_BRUSH(25), SYSTEM_BRUSH(26), SYSTEM_BRUSH(27),
    SYSTEM_BRUSH(28), SYSTEM_BRUSH(29), SYSTEM_BRUSH(30),
};
#undef SYSTEM_BRUSH
static Context contexts[DCS];
static unsigned context_used[DCS], display_thread[DCS];
static void release_context(Context *d);
// Native display handles are private to the calling UI thread. Keep each
// backing image alive independently until its own HWND is destroyed.
typedef struct {
  Handle owner;
  unsigned char presenting;
  Context dc;
  Object bitmap;
  int caret_x, caret_y, caret_width, caret_height, gray;
} Surface;
static Surface surfaces[SURFACES];
static unsigned generation, pixels;


static Object *object(Handle id) {
  if (id - SYS_BRUSH < SYS_COLORS)
    return &system_brushes[id - SYS_BRUSH];
  Object *p = &objects[id % OBJECTS];
  return p->kind && p->id == id ? p : NULL;
}
static Object *make(unsigned kind) {
  for (int i = STOCK; i < OBJECTS; i++) {
    Object *o = &objects[i];
    if (o->kind)
      continue;
    *o = (Object){.kind = kind,
                  .id = 0x10000000u | ((__atomic_add_fetch(&generation, 1, __ATOMIC_RELAXED) & 0x3fffu) * OBJECTS) |
                        (unsigned)i};
    return o;
  }
  return NULL;
}
static Object *stock(unsigned n) {
  static const Color shades[] = {0xffffff, 0xc0c0c0, 0x808080, 0x404040, 0,
                                 0,        0xffffff, 0,        0};
  if (n >= STOCK || n == 9)
    return NULL;
  Object *o = &objects[n];
  if (!o->kind) {
    o->id = 0x10000000u + n;
    o->kind = n <= 5 || n == 18     ? BRUSH
              : n <= 8 || n == 19   ? PEN
              : n == DEFAULT_PALETTE ? PALETTE
              : n == DEFAULT_BITMAP ? BITMAP
                                    : FONT;
    if (n == DEFAULT_PALETTE) {
      // The 20 static colors of the Windows default logical palette, BGR.
      static Color colors[] = {
          0, 0x000080, 0x008000, 0x008080, 0x800000, 0x800080, 0x808000,
          0xc0c0c0, 0xc0dcc0, 0xf0caa6, 0xf0fbff, 0xa4a0a0, 0x808080,
          0x0000ff, 0x00ff00, 0x00ffff, 0xff0000, 0xff00ff, 0xffff00, 0xffffff};
      o->entries = colors;
      o->entry_count = sizeof(colors) / sizeof(*colors);
    }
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
static int reserve_pixels(int w, int h) {
  if (w < 1 || h < 1 || w > MAX_EDGE || h > MAX_EDGE)
    return 0;
  unsigned used = __atomic_load_n(&pixels, __ATOMIC_RELAXED);
  do {
    if ((unsigned)(w * h) > MAX_PIXELS - used)
      return 0;
  } while (!__atomic_compare_exchange_n(&pixels, &used, used + w * h, 0,
                                         __ATOMIC_RELAXED, __ATOMIC_RELAXED));
  return 1;
}
static int allocate(Image *im, int w, int h, int bottom_up) {
  if (!reserve_pixels(w, h))
    return 0;
  Color *ptr = HeapAlloc(GetProcessHeap(), 8, (size_t)w * h * 4);
  if (!ptr) {
    __atomic_sub_fetch(&pixels, w * h, __ATOMIC_RELAXED);
    return 0;
  }
  *im = (Image){ptr, w, h, bottom_up};
  return 1;
}
static void release(Image *im) {
  if (im->bits) {
    __atomic_sub_fetch(&pixels, im->w * im->h, __ATOMIC_RELAXED);
    HeapFree(GetProcessHeap(), 0, im->bits);
    *im = (Image){0};
  }
}
static void select_into(Context *d, Object *o) {
  Object **slot = &d->selected[o->kind];
  if (*slot)
    __atomic_sub_fetch(&(*slot)->refs, 1, __ATOMIC_RELAXED);
  *slot = o;
  __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED);
}
static void initialize(Context *d, Handle id, Object *bm) {
  *d = (Context){
      .graphics = 1, .world = {1, 0, 0, 1, 0, 0},
      .mode = 1, .window_ext = {1, 1}, .viewport_ext = {1, 1},
      .id = id, .bk_mode = 2, .rop = 13, .stretch = 3, .background = 0xffffff, .dc_brush = 0xffffff};
  select_into(d, stock(WHITE_BRUSH));
  select_into(d, stock(BLACK_PEN));
  select_into(d, stock(DEFAULT_FONT));
  select_into(d, stock(DEFAULT_PALETTE));
  select_into(d, bm);
}
Handle wxe_class_background(Handle);
IMPORT Color GetSysColor(int);
EXPORT Handle GetSysColorBrush(int index) {
  return (unsigned)index < SYS_COLORS ? SYS_BRUSH + index : 0;
}
static Color brush_color(Object *o) {
  return o->id - SYS_BRUSH < SYS_COLORS ? swap_rb(GetSysColor((int)(o->id - SYS_BRUSH))) : o->color;
}
static Color canvas_background(Handle id, const Context *d) {
  Handle h = wxe_class_background(id);
  if (h && h <= 31)
    return swap_rb(GetSysColor((int)h - 1));
  Object *b = object(h);
  if (!b || b->kind != BRUSH || b->style == 5)
    return d->background;
  return b == &objects[18] ? d->dc_brush : brush_color(b);
}
// A window normally has the slot of its number, or one shortly after it.
static Surface *surface_slot(Handle id, unsigned step) {
  return &surfaces[(id + step) % SURFACES];
}
static Surface *find_surface(Handle id) {
  if (id)
    for (unsigned i = 0; i < SURFACES; ++i) {
      Surface *slot = surface_slot(id, i);
      if (__atomic_load_n(&slot->owner, __ATOMIC_ACQUIRE) == id)
        return slot;
    }
  return NULL;
}
// DXGI can present from a worker while the UI thread resizes or
// destroys a child. Guard the window pixels until the upload completes.
#ifndef WXE_HOST_TEST
IMPORT void Sleep(unsigned);
#endif
static void unlock_surface(Surface *s) {
  __atomic_clear(&s->presenting, __ATOMIC_RELEASE);
}
static Surface *lock_surface(Handle id) {
  Surface *s = find_surface(id);
  if (!s) return NULL;
  while (__atomic_test_and_set(&s->presenting, __ATOMIC_ACQUIRE)) {
#ifndef WXE_HOST_TEST
    Sleep(0);
#endif
  }
  if (__atomic_load_n(&s->owner, __ATOMIC_ACQUIRE) == id) return s;
  unlock_surface(s);
  return NULL;
}
static Context *context(Handle id);
void wxe_window_erased(Handle, int);
void *wxe_begin_present(Handle id) {
#ifndef WXE_HOST_TEST
  wxe_window_erased(id, 1);
#endif
  return context(id) ? lock_surface(id) : NULL;
}
void wxe_end_present(void *token) {
  if (token) unlock_surface(token);
}
void wxe_gdi_destroy(Handle id) {
  Surface *slot = lock_surface(id);
  if (!slot)
    return;
  discard_states(&slot->dc, 1);
  release_selection(&slot->dc);
  release(&slot->bitmap.image);
  slot->caret_width = 0;
  __atomic_store_n(&slot->owner, 0, __ATOMIC_RELEASE);
  unlock_surface(slot);
}
// Only registered guest children in the control range receive a DC.
static int child_dc(Handle id) { return id >= 0x40000000 && id < 0x7ffe0000; }
static int is_display_dc(Handle id) {
  // WxeGetSurface(NULL) only identifies the default window. Validate other HWNDs
  // against the calling thread, including older top-level siblings.
  return id && WxeGetSurface(id == UINT32_MAX ? 0 : id) == id;
}
static Context *context(Handle id) {
  if (!id)
    return NULL;
  Context *d = &contexts[id % DCS];
  if (d->id == id)
    return d;
  if (!is_display_dc(id))
    return NULL;
  Surface *current = find_surface(id);
  if (current)
    return &current->dc;
  Rect r;
  if (!GetClientRect(id, &r))
    return NULL;
  for (unsigned i = 0; i < SURFACES; ++i) {
    Surface *slot = surface_slot(id, i);
    Handle empty = 0;
    if (!__atomic_compare_exchange_n(&slot->owner, &empty, UINTPTR_MAX, 0,
                                     __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
      continue;
    // A window can start with an empty client rect while its owner measures
    // text for layout. Selecting a font must not require a drawable bitmap.
    if (r.right && r.bottom && !allocate(&slot->bitmap.image, r.right, r.bottom, 0)) {
      __atomic_store_n(&slot->owner, 0, __ATOMIC_RELEASE);
      return NULL;
    }
    slot->bitmap.kind = BITMAP;
    initialize(&slot->dc, id, &slot->bitmap);
    slot->dc.window = 1;
    if (slot->bitmap.image.bits) {
      Color bg = canvas_background(id, &slot->dc);
      fill(&slot->bitmap.image, 0, 0, r.right, r.bottom, bg);
    }
    __atomic_store_n(&slot->owner, id, __ATOMIC_RELEASE);
    return &slot->dc;
  }
  return NULL;
}
// The pixels as they are, also in the middle of a drawing.
static Image *raw_image(Context *d) {
  if (!d)
    return NULL;
  if (d->screen)
    return raw_image(context(WxeGetSurface(d->target)));
  Image *im = &d->selected[BITMAP]->image;
  if (!im->bits && d->window) {
    // Allocate on the first draw after SetWindowPos gives the client area
    // a size. Retain all selections made on the metrics-only DC.
    Rect r;
    if (!GetClientRect(d->id, &r) || !allocate(im, r.right, r.bottom, 0))
      return NULL;
    fill(im, 0, 0, r.right, r.bottom, canvas_background(d->id, d));
  }
  return im->bits ? im : NULL;
}
static Image *image(Context *d) {
  Image *im = raw_image(d);
  if (im && !d->screen)
    wxe_dib_load(&d->selected[BITMAP]->mirror);
  return im;
}
static Rect restrict_bounds(Rect box, Rect clip) {
  box.left = max_i(box.left, clip.left);
  box.top = max_i(box.top, clip.top);
  box.right = min_i(box.right, clip.right);
  box.bottom = min_i(box.bottom, clip.bottom);
  return box;
}
// A bitmap may be selected into another DC later. Application clipping
// belongs to the destination context, not the underlying storage.
static Rect dc_bounds(const Context *dc, Rect box) {
  if (dc->shaped)
    box = restrict_bounds(box, dc->window_bounds);
  if (dc->clipped)
    box = restrict_bounds(box, dc->app_clip);
  return box;
}
static void changed(Context *d) {
  if (d && d->screen)
    d = context(WxeGetSurface(d->target));
  if (d && d->window)
    d->dirty = 1;
  if (d)
    wxe_dib_store(&d->selected[BITMAP]->mirror);
}
// GDI+ uses the same pixels as GDI. A positive DIB height stores rows
// bottom-up, so pass the logical top row and a signed stride.
Color *wxe_dc_pixels(Handle id, int *width, int *height, int *pitch) {
  Image *im = image(context(id));
  if (!im)
    return NULL;
  *width = im->w;
  *height = im->h;
  *pitch = im->bottom_up ? -im->w : im->w;
  return row(im, 0);
}
const Color *wxe_bitmap_pixels(Handle id, int *width, int *height, int *pitch) {
  Object *o = object(id);
  if (!o || o->kind != BITMAP || !o->image.bits)
    return NULL;
  Image *im = &o->image;
  wxe_dib_load(&o->mirror);
  *width = im->w;
  *height = im->h;
  *pitch = im->bottom_up ? -im->w : im->w;
  return row(im, 0);
}
int wxe_dc_valid(Handle id, const Color *bits, unsigned w, unsigned h) {
  Image *im = raw_image(context(id));
  return im && row(im, 0) == bits && im->w == (int)w && im->h == (int)h;
}
void wxe_dc_dirty(Handle id) { changed(context(id)); }
// GDI+ draws on the pixels later, until wxe_dc_end or the next GDI call.
void wxe_dc_begin(Handle id) {
  Context *d = context(id);
  if (!image(d))
    return;
  changed(d);
  if (!d->screen)
    d->selected[BITMAP]->mirror.drawing = 1;
}
void wxe_dc_end(Handle id) {
  Context *d = context(id);
  if (d && !d->screen && d->selected[BITMAP]->mirror.drawing)
    wxe_dib_store(&d->selected[BITMAP]->mirror);
}

#if defined(WXE_GRAPHICS_STATS) && !defined(WXE_HOST_TEST)
unsigned wxe_graphics_totals[GS_COUNT];
IMPORT void OutputDebugStringA(const char *);
void wxe_graphics_report(void) {
  char line[16 + GS_COUNT * 11] = "[wxe-gfx]";
  unsigned n = 9;
  for (unsigned i = 0; i < GS_COUNT; ++i) {
    unsigned v = __atomic_load_n(wxe_graphics_totals + i, __ATOMIC_RELAXED);
    char digits[10];
    unsigned used = 0;
    do { digits[used++] = '0' + v % 10; v /= 10; } while (v);
    line[n++] = ' ';
    while (used) line[n++] = digits[--used];
  }
  line[n++] = '\n';
  line[n] = 0;
  OutputDebugStringA(line);
}
#endif
static int present_surface(Surface *slot, Handle id) {
  GFX_COUNT(GS_GDI_PRESENT);
  wxe_graphics_report();
  Image *im = &slot->bitmap.image;
  if (child_dc(id)) {
    if (!im->bits || !WxeControlPixels(id, im->w, im->h, im->bits))
      return 0;
    slot->dc.dirty = 0;
    return 1;
  }
  Header info = {
      .size = 40, .width = im->w, .height = -im->h, .planes = 1, .depth = 32};
  if (SetDIBitsToDevice(slot->dc.id, 0, 0, im->w, im->h, 0, 0, 0, im->h,
                        im->bits, &info, 0) != im->h)
    return 0;
  slot->dc.dirty = 0;
  return 1;
}
// Paint the caret only into the synchronous presentation. GDI reads
// and subsequent application drawing still see the original pixels.
static void invert_caret(Surface *s) {
  Image *im = &s->bitmap.image;
  if (!s->caret_width || !im->bits) return;
  int64_t right = (int64_t)s->caret_x + s->caret_width;
  int64_t bottom = (int64_t)s->caret_y + s->caret_height;
  for (int y = max_i(s->caret_y, 0); y < bottom && y < im->h; ++y)
    for (int x = max_i(s->caret_x, 0); x < right && x < im->w; ++x)
      if (!s->gray || !((x ^ y) & 1)) row(im, y)[x] ^= 0xffffff;
}
int wxe_dc_present(Handle id) {
  Surface *slot = find_surface(id);
  if (!slot || !slot->dc.dirty) return 1;
  invert_caret(slot);
  int ok = present_surface(slot, id);
  invert_caret(slot);
  return ok;
}
#ifndef _M_IX86
IMPORT int WxeLayerPixels(Handle, int, int, unsigned, unsigned, int, int,
                          unsigned, unsigned, const void *, const void *, unsigned);
EXPORT int SetWindowPos(Handle, Handle, int, int, int, int, unsigned);
intptr_t GetWindowLongPtrW(Handle, int);
#include "layer_pixels.h"
// The program supplies the whole picture.
static int update_layer(Handle window, const int *place, const int *extent, Handle source, const int *origin,
                        Color key, const unsigned char *blend, unsigned flags, int fixed) {
  LayerMix mix = {layer_key(key), flags & 1, (flags & 2) && blend && blend[3] == 1, (flags & 2) && blend ? blend[2] : 255};
  if (!(GetWindowLongPtrW(window, -20) & 0x80000) || child_dc(window) || flags > 4 || (!extent) != (!source) ||
      ((flags & 2) && (!blend || blend[0] || blend[3] > 1))) {
    SetLastError(87);
    return 0;
  }
  Rect now;
  if (fixed && extent && GetClientRect(window, &now) && (now.right != extent[0] || now.bottom != extent[1])) {
    SetLastError(31); // ERROR_GEN_FAILURE
    return 0;
  }
  if (place && !SetWindowPos(window, 0, place[0], place[1], 0, 0, 0x15)) return 0;
  if (!source) return 1;
  if (extent[0] <= 0 || extent[1] <= 0 || extent[0] > 4096 || extent[1] > 4096 || !GetClientRect(window, &now)) {
    SetLastError(87);
    return 0;
  }
  if ((now.right != extent[0] || now.bottom != extent[1]) &&
      !SetWindowPos(window, 0, 0, 0, extent[0], extent[1], 0x16))
    return 0;
  Image *im = image(context(source)), out = {0};
  if (!im || !allocate(&out, extent[0], extent[1], 0)) {
    SetLastError(im ? 8 : 6);
    return 0;
  }
  for (int y = 0; y < extent[1]; ++y) {
    int64_t sy = (int64_t)y + (origin ? origin[1] : 0);
    layer_line(row(&out, y), extent[0], sy < 0 || sy >= im->h ? NULL : row(im, (int)sy), im->w, origin ? origin[0] : 0, mix);
  }
  Header info = {.size = 40, .width = out.w, .height = -out.h, .planes = 1, .depth = 32};
  int ok = WxeLayerPixels(window, 0, 0, out.w, out.h, 0, 0, 0, out.h, out.bits, &info, 0) == out.h;
  release(&out);
  if (!ok) SetLastError(31);
  return ok;
}
EXPORT int UpdateLayeredWindow(Handle window, Handle screen, const int *place, const int *extent, Handle source,
                               const int *origin, Color key, const unsigned char *blend, unsigned flags) {
  (void)screen;
  return update_layer(window, place, extent, source, origin, key, blend, flags, 0);
}
typedef struct {
  unsigned size;
  Handle screen;
  const int *place, *extent;
  Handle source;
  const int *origin;
  Color key;
  const unsigned char *blend;
  unsigned flags;
  const Rect *dirty;
} LayerUpdate;
_Static_assert(sizeof(LayerUpdate) == 80, "UPDATELAYEREDWINDOWINFO");
// The changed part is a hint. The whole picture is always at hand.
// ULW_EX_NORESIZE (8) forbids a picture of another size than the window.
EXPORT int UpdateLayeredWindowIndirect(Handle window, const LayerUpdate *u) {
  if (!u || u->size != sizeof *u) {
    SetLastError(87);
    return 0;
  }
  return update_layer(window, u->place, u->extent, u->source, u->origin, u->key, u->blend, u->flags & ~8u,
                      (u->flags & 8) != 0);
}
#endif
void wxe_repaint_layer(Handle id) {
  Surface *slot = find_surface(id);
  if (!slot || !slot->bitmap.image.bits) return;
  slot->dc.dirty = 1;
  wxe_dc_present(id);
}
int wxe_draw_caret(Handle h, int x, int y, int width, int height, int gray) {
  if (!context(h)) return 0;
  Surface *s = find_surface(h);
  if (!s) return 0;
  s->caret_x = x;
  s->caret_y = y;
  s->caret_width = width;
  s->caret_height = height;
  s->gray = gray;
  s->dc.dirty = 1;
  return wxe_dc_present(h);
}
EXPORT int GdiFlush(void) {
  int ok = 1;
  for (unsigned i = 0; i < SURFACES; ++i) {
    Handle id = __atomic_load_n(&surfaces[i].owner, __ATOMIC_ACQUIRE);
    if (id && id != UINTPTR_MAX && is_display_dc(id) && !wxe_dc_present(id))
      ok = 0;
  }
  return ok;
}
IMPORT int WxeUpdateRegion(Handle, void *, unsigned);
int ValidateRect(Handle, const int *);
EXPORT int GetUpdateRect(Handle, Rect *, int);
// A retained display DC can outlive a change of window dimensions.
// Keep the DC and its selected objects, replacing only the backing image.
// `keep` retains what both sizes have in common.
static int resize_display_dc(Handle id, Rect bounds, int keep) {
  int replaced = 0;
  Surface *slot = lock_surface(id);
  if (!slot)
    return 0;
  Image *im = &slot->bitmap.image;
  if (im->w != bounds.right || im->h != bounds.bottom) {
    Image next = {0};
    if (bounds.right && bounds.bottom) {
      if (!allocate(&next, bounds.right, bounds.bottom, 0)) {
        unlock_surface(slot);
        return 0;
      }
      fill(&next, 0, 0, next.w, next.h, canvas_background(id, &slot->dc));
      int common = im->w < next.w ? im->w : next.w;
      for (int y = 0; keep && im->bits && y < im->h && y < next.h; ++y)
        __builtin_memcpy(row(&next, y), row(im, y), (size_t)common * 4);
    }
    release(im);
    *im = next;
    slot->dc.dirty = 0;
    replaced = 1;
  }
  unlock_surface(slot);
#ifndef WXE_HOST_TEST
  if (replaced) wxe_window_erased(id, 0);
#endif
  (void)replaced;
  return 1;
}
// DirectX presents without BeginPaint, so its frames bring the pixels of the
// window to the present client size themselves.
void wxe_dc_fit(Handle id) {
  Rect bounds;
  if (context(id) && GetClientRect(id, &bounds)) resize_display_dc(id, bounds, 0);
}
// A program can also draw after a new size without BeginPaint. A window that
// has no pixels yet gets them with its first drawing.
static void fit_to_window(Handle id) {
  Context *d = context(id);
  Rect bounds;
  if (d && d->selected[BITMAP]->image.bits && GetClientRect(id, &bounds))
    resize_display_dc(id, bounds, 1);
}
EXPORT int SaveDC(Handle);
EXPORT int RestoreDC(Handle, int);
EXPORT int IntersectClipRect(Handle, int, int, int, int);
uintptr_t SendMessageW(Handle, unsigned, uintptr_t, uintptr_t);
int wxe_take_erase(Handle);
EXPORT Handle BeginPaint(Handle window, Paint *ps) {
  if (!ps || !window)
    return 0;
  *ps = (Paint){0};
  Handle id = WxeGetSurface(window);
  if (!id || !context(id) || !GetClientRect(window, &ps->rect))
    return 0;
  if (!resize_display_dc(id, ps->rect, 0))
    return 0;
  GetUpdateRect(window, &ps->rect, 0);
  ValidateRect(window, NULL);
#ifndef WXE_HOST_TEST
  if (wxe_take_erase(window)) {
    // Only the invalid area may lose its content.
    int saved = SaveDC(id);
    IntersectClipRect(id, ps->rect.left, ps->rect.top, ps->rect.right, ps->rect.bottom);
    ps->erase = !SendMessageW(window, 0x14, id, 0);
    RestoreDC(id, saved);
  }
#endif
  return ps->dc = id;
}
EXPORT int EndPaint(Handle window, const Paint *ps) {
  return ps && window && ps->dc && find_surface(ps->dc) && WxeGetSurface(window) == ps->dc &&
         wxe_dc_present(ps->dc);
}
EXPORT int ReleaseDC(Handle window, Handle id) {
  unsigned i = id % DCS;
  if (id && contexts[i].id == id && display_thread[i]) {
    if (contexts[i].target != window || display_thread[i] != GetCurrentThreadId())
      return 0;
    // Desktop and message-only window DCs own no pixels to publish.
    Handle surface = window == 1 ? 0 : WxeGetSurface(window);
    int ok = surface ? wxe_dc_present(surface) : window == 1 || IsWindow(window);
    release_context(&contexts[i]);
    return ok;
  }
  return window && id && WxeGetSurface(window) == id && wxe_dc_present(id);
}
// Kernels predating VREFRESH return zero. Use the nominal anyOS virtual
// desktop cadence only then. A zero rate breaks frame-time calculations.
static int display_frequency(void) {
  int hz = WxeGetDisplayCaps(116);
  return hz > 1 ? hz : 60;
}

EXPORT int GetDeviceCaps(Handle id, int index) {
  // Querying monitor DPI before CreateWindow must not allocate a bitmap.
  if (!id || (!is_display_dc(id) && contexts[id % DCS].id != id))
    return 0;
  return index == 116 ? display_frequency() : WxeGetDisplayCaps(index);
}

// A number that differs whenever the display mode does. Callers only
// compare it with an earlier result.
EXPORT unsigned GetSystemPaletteUse(Handle id) {
  // TrueColor displays have no physical palette. SYSPAL_ERROR applies
  // both to invalid contexts and to raster devices without RC_PALETTE.
  return (GetDeviceCaps(id, 38) & 0x100) ? 1u : 0u;
}

#include "gdi_mapping.h"

// WXE presents one logical monitor per desktop. Use the same DPI policy
// and dimensions as GetDeviceCaps, including before the first window.
typedef int (*MonitorProc)(Handle, Handle, const Rect *, intptr_t);

static Rect screen_rect(void) {
  return (Rect){0, 0, WxeGetDisplayCaps(8), WxeGetDisplayCaps(10)};
}
#include "display_settings.h"
EXPORT unsigned GdiEntry13(void) { return display_uniqueness(screen_rect(), display_frequency()); }
EXPORT int EnumDisplayMonitors(Handle dc, const Rect *clip, MonitorProc callback,
                               intptr_t data) {
  if (!callback || (dc && dc != WxeGetSurface(0) &&
      (contexts[dc % DCS].id != dc || !contexts[dc % DCS].screen)))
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
#include "monitor.h"
#include "display_config.h"
#include "gdi_wgl.h"
EXPORT Handle MonitorFromPoint(Point pt, unsigned flags) {
  Rect r = screen_rect();
  return (pt.x >= 0 && pt.y >= 0 && pt.x < r.right && pt.y < r.bottom)
      || flags == 1 || flags == 2;
}
EXPORT Handle MonitorFromWindow(Handle window, unsigned flags) {
  return window == 1 || (window && WxeGetSurface(window)) || flags == 1 || flags == 2;
}
EXPORT Handle CreateCompatibleDC(Handle source) {
  if (source && source != WxeGetSurface(0) && !context(source))
    return 0;
  for (unsigned i = 0; i < DCS; i++) {
    unsigned empty = 0;
    if (!__atomic_compare_exchange_n(&context_used[i], &empty, 1, 0,
                                     __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
      continue;
    Handle id = 0x20000000u | ((__atomic_add_fetch(&generation, 1, __ATOMIC_RELAXED) & 0x1fffu) * DCS) | i;
    initialize(&contexts[i], id, stock(DEFAULT_BITMAP));
    return id;
  }
  return 0;
}
// A DISPLAY DC has independent drawing state but shares the window surface.
// The display capabilities are available before the first window exists.
// Screen DCs ignore the output port and an initialization DEVMODE.
static Handle display_dc(const void *driver, const void *device, int wide) {
  if (!display_dc_name(driver, device, wide) || !WxeGetSurface(0))
    return 0;
  Handle id = CreateCompatibleDC(0);
  if (id)
    contexts[id % DCS].screen = 1;
  return id;
}
EXPORT Handle CreateDCA(const char *driver, const char *device, const char *output,
                        const void *mode) {
  (void)output, (void)mode;
  return display_dc(driver, device, 0);
}
EXPORT Handle CreateDCW(const uint16_t *driver, const uint16_t *device,
                        const uint16_t *output, const void *mode) {
  (void)output, (void)mode;
  return display_dc(driver, device, 1);
}
// A common screen DC has independent selections and clipping until
// ReleaseDC. The native surface ID alone is not a unique context handle.
// WXE owns the application surface. anyOS retains the native frame and
// title bar, so drawing is limited to the application's pixel bounds.
EXPORT Handle GetWindowDC(Handle window) {
  // The desktop pseudo-HWND (1) remains a valid display DC after the
  // application creates windows. It must not alias their backing pixels.
  // A valid window without a surface (HWND_MESSAGE or a hidden helper) gets
  // a metric DC. It selects fonts and reports device caps, but draws nothing.
  if (window != 1 && !WxeGetSurface(window) && !IsWindow(window)) return 0;
  Handle id = CreateCompatibleDC(0);
  if (id) {
    contexts[id % DCS].screen = 1;
    contexts[id % DCS].target = window;
    display_thread[id % DCS] = GetCurrentThreadId();
  }
  return id;
}
EXPORT Handle GetDC(Handle window) {
  Handle surface = window > 1 ? WxeGetSurface(window) : 0;
  if (surface) fit_to_window(surface);
  return surface ? surface : GetWindowDC(window);
}
static void release_context(Context *d) {
  unsigned i = d->id % DCS;
  discard_states(d, 1);
  release_selection(d);
#ifndef WXE_HOST_TEST
  if (d->recorder) wxe_meta_drop(d->recorder);
  d->recorder = NULL;
#endif
  d->id = 0;
  display_thread[i] = 0;
  __atomic_store_n(&context_used[i], 0, __ATOMIC_RELEASE);
}
EXPORT int DeleteDC(Handle id) {
  Context *d = context(id);
  if (!d || d->window || display_thread[id % DCS])
    return 0;
  release_context(d);
  return 1;
}
EXPORT int DeleteObject(Handle id) {
  Object *o = object(id);
  if (!o || o->refs || id - SYS_BRUSH < SYS_COLORS || o < objects + STOCK)
    return 0;
  RECORD_FORGET(id);
  if (o->view) {
    if (!UnmapViewOfFile(o->view))
      return 0;
    o->view = NULL;
    if (o->mirror.rows) {
      release(&o->image);
    } else {
      __atomic_sub_fetch(&pixels, o->image.w * o->image.h, __ATOMIC_RELAXED);
      o->image = (Image){0};
    }
  } else {
    if (o->mirror.rows)
      HeapFree(GetProcessHeap(), 0, o->mirror.rows);
    release(&o->image);
  }
  if (o->mirror.colors)
    HeapFree(GetProcessHeap(), 0, o->mirror.colors);
  o->mirror = (DibMirror){0};
  if (o->entries)
    HeapFree(GetProcessHeap(), 0, o->entries);
  if (o->parts)
    HeapFree(GetProcessHeap(), 0, o->parts);
  o->kind = NONE;
  return 1;
}
// Query the live handle tables without acquiring a display backing store.
// The display DC may refer to a window whose client area is still empty.
EXPORT unsigned GetObjectType(Handle id) {
  if (!id)
    return 0;
#ifndef WXE_HOST_TEST
  if (wxe_meta_is_file(id)) return 13; // OBJ_ENHMETAFILE
#endif
  Object *o = object(id);
  if (o) {
    switch (o->kind) {
    case PEN: return 1;
    case BRUSH: return 2;
    case PALETTE: return 5;
    case FONT: return 6;
    case BITMAP: return 7;
    case REGION: return 8;
    default: return 0;
    }
  }
  Context *d = &contexts[id % DCS];
  if (d->id == id)
    return d->recorder ? 12 : d->screen ? 3 : 10; // OBJ_ENHMETADC / OBJ_DC / OBJ_MEMDC
  return is_display_dc(id) ? 3 : 0;
}
// Win32 OBJ_* values differ from our private selection indices. A display
// backing store is not an application-selectable HBITMAP.
EXPORT Handle GetCurrentObject(Handle id, unsigned type) {
  Context *d = context(id);
  if (!d)
    return 0;
  switch (type) {
  case 1: return d->selected[PEN]->id;
  case 2: return d->selected[BRUSH]->id;
  case 5: return d->selected[PALETTE]->id;
  case 6: return d->selected[FONT]->id;
  case 7: return d->screen || d->window ? 0 : d->selected[BITMAP]->id;
  default: return 0;
  }
}
EXPORT Handle SelectObject(Handle id, Handle obj) {
  Context *d = context(id);
  Object *o = object(obj);
  if (!o || !d || o->kind == REGION || o->kind == PALETTE)
    return 0;
  Object *old = d->selected[o->kind];
  if (o->kind == BITMAP &&
      (d->window || d->screen || d->recorder || (o != stock(DEFAULT_BITMAP) && o->refs && o != old)))
    return 0;
  select_into(d, o);
#ifndef WXE_HOST_TEST
  if (d->recorder && !wxe_meta_select(d->recorder, id, obj)) {
    select_into(d, old);
    return 0;
  }
#endif
  return old->id;
}
typedef struct {
  uint16_t version, count;
  Color entries[];
} LogicalPalette;
EXPORT Handle CreatePalette(const LogicalPalette *source) {
  if (!source || source->version != 0x300)
    return 0;
  unsigned count = source->count;
  if (!count || count > 256)
    return 0;
  Object *o = make(PALETTE);
  if (!o)
    return 0;
  o->entries = HeapAlloc(GetProcessHeap(), 0, count * sizeof(Color));
  if (!o->entries) {
    o->kind = NONE;
    return 0;
  }
  __builtin_memcpy(o->entries, source->entries, count * sizeof(Color));
  o->entry_count = count;
  return o->id;
}
EXPORT unsigned GetPaletteEntries(Handle id, unsigned start, unsigned count, Color *out) {
  Object *o = object(id);
  if (!o || o->kind != PALETTE)
    return 0;
  if (!out)
    return o->entry_count;
  if (start >= o->entry_count)
    return 0;
  if (count > o->entry_count - start)
    count = o->entry_count - start;
  __builtin_memcpy(out, o->entries + start, count * sizeof(Color));
  return count;
}
EXPORT unsigned SetPaletteEntries(Handle id, unsigned start, unsigned count, const Color *in) {
  Object *o = object(id);
  if (!o || o->kind != PALETTE || !in || start >= o->entry_count)
    return 0;
  if (count > o->entry_count - start)
    count = o->entry_count - start;
  __builtin_memcpy(o->entries + start, in, count * sizeof(Color));
  return count;
}
// Pixels hold their color here and no index that a palette could change.
EXPORT int UpdateColors(Handle id) { return context(id) != 0; }
EXPORT Handle SelectPalette(Handle id, Handle palette, int background) {
  (void)background; // No foreground/background distinction on a true-color DC.
  Context *d = context(id);
  Object *o = object(palette);
  if (!d || !o || o->kind != PALETTE)
    return 0;
  Handle previous = d->selected[PALETTE]->id;
  select_into(d, o);
  return previous;
}
EXPORT unsigned RealizePalette(Handle id) {
  // True-color displays have no mutable system palette entries.
  return context(id) ? 0 : ~0u;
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
// Device-dependent bitmaps match the native 32-bit display or carry a
// 1-bit mask. Store mask samples in the existing raster as black/white,
// applying the destination DC colors only when transferring the mask.
EXPORT Handle CreateBitmap(int w, int h, unsigned planes, unsigned depth, const void *data) {
  if (w < 0 || h < 0 || planes != 1 || (depth != 1 && depth != 32))
    return 0;
  if (!w || !h) {
    w = h = 1;
    depth = 1;
    data = NULL;
  }
  Handle id = bitmap(w, h, 0);
  if (!id)
    return 0;
  Object *o = object(id);
  o->monochrome = depth == 1;
  if (data) {
    const uint8_t *src = data;
    int stride = ((w * depth + 15) / 16) * 2;
    for (int y = 0; y < h; ++y, src += stride) {
      Color *line = row(&o->image, y);
      for (int x = 0; x < w; ++x) {
        if (depth == 1)
          line[x] = src[x / 8] & (0x80 >> (x % 8)) ? 0xffffff : 0;
        else
          __builtin_memcpy(line + x, src + x * 4, 4);
      }
    }
  }
  return id;
}
// OBM_CHECKBOXES is a 4 by 3 strip of 13-pixel cells, also used to
// measure classic checkboxes. Keep the system bitmap separate from
// application RT_BITMAP identifiers and return a fresh DDB per load.
#include "win32/check_boxes.h"
Handle wxe_checkbox_bitmap(void) {
  Handle id = bitmap(CHECK_SHEET_W, CHECK_SHEET_H, 0);
  if (!id)
    return 0;
  for (int j = 0; j < CHECK_SHEET_H; ++j) {
    Color *line = row(&object(id)->image, j);
    for (int i = 0; i < CHECK_SHEET_W; ++i) line[i] = check_sheet_pixel(i, j);
  }
  return id;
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
// BITMAPV4HEADER stores the channel masks at the same offset as the
// three DWORDs following a 40-byte BITMAPINFOHEADER. Only accept layouts
// matching the native pixel representation, without reinterpreting colors.
static const unsigned dib_rgb_masks[3] = {0xff0000, 0x00ff00, 0x0000ff};
static int indexed(const Header *h) { // with a color table
  if (!h || (h->depth != 1 && h->depth != 4 && h->depth != 8) || h->used > 1u << h->depth)
    return 0;
  Header check = *h;
  check.depth = 32;
  return valid_dib(&check);
}
static unsigned table_size(const Header *h) { return h->used ? h->used : 1u << h->depth; }
// Rows with a color table as rows of 32 bits.
static void *expand_rows(const Header *h, const void *bits, int rows, Header *out) {
  const Color *colors = (const Color *)((const uint8_t *)h + h->size);
  unsigned n = table_size(h);
  int stride = wxe_dib_stride(h->width, h->depth);
  Color *all = HeapAlloc(GetProcessHeap(), 0, (size_t)h->width * rows * 4);
  for (int y = 0; all && y < rows; ++y)
    for (int x = 0; x < h->width; ++x) {
      unsigned i = wxe_dib_index((const uint8_t *)bits + (size_t)y * stride, x, h->depth);
      all[(size_t)y * h->width + x] = i < n ? colors[i] & 0xffffff : 0;
    }
  *out = (Header){.size = 40, .width = h->width, .height = h->height, .planes = 1, .depth = 32};
  return all;
}
static int valid_section(const Header *h) {
  if (!h)
    return 0;
  if (indexed(h))
    return 1;
  if (h->compression != 3) // BI_BITFIELDS
    return valid_dib(h);
  if (h->depth != 32)
    return 0;
  if (h->size != 40 && h->size != 52 && h->size != 56 && h->size != 108 && h->size != 124)
    return 0;
  Header check = *h;
  check.compression = 0;
  if (!valid_dib(&check))
    return 0;
  const unsigned *masks = (const unsigned *)(h + 1);
  for (int i = 0; i < 3; ++i)
    if (masks[i] != dib_rgb_masks[i])
      return 0;
  return h->size < 56 || masks[3] == 0 || masks[3] == 0xff000000;
}
EXPORT Handle CreateDIBSection(Handle id, const Header *h, unsigned usage,
                               void **out, Handle mapping, unsigned offset) {
  if (out) // A program that only draws into the bitmap may leave it out.
    *out = NULL;
  if ((id && !context(id)) || !valid_section(h) || usage ||
      (mapping && (offset & 3)))
    return 0;
  int height = h->height < 0 ? -h->height : h->height;
  int stride = wxe_dib_stride(h->width, h->depth), mirrored = h->depth != 32;
  Handle result;
  if (mapping) {
    // A DIB offset is DWORD-aligned, while section views must start at
    // the 64 KiB allocation granularity. Keep the actual view for unmap.
    Object *o = make(BITMAP);
    if (!o)
      return 0;
    if (mirrored ? !allocate(&o->image, h->width, height, 0)
                 : !reserve_pixels(h->width, height)) {
      o->kind = NONE;
      return 0;
    }
    unsigned delta = offset & 0xffff;
    size_t bytes = (size_t)stride * height;
    o->view = MapViewOfFile(mapping, 2, 0, offset - delta, bytes + delta);
    if (!o->view) {
      if (mirrored)
        release(&o->image);
      else
        __atomic_sub_fetch(&pixels, h->width * height, __ATOMIC_RELAXED);
      o->kind = NONE;
      return 0;
    }
    o->section = mapping;
    o->offset = offset;
    if (mirrored)
      o->mirror.rows = (uint8_t *)o->view + delta;
    else
      o->image = (Image){(Color *)((uint8_t *)o->view + delta), h->width, height, h->height > 0};
    result = o->id;
  } else {
    result = bitmap(h->width, height, !mirrored && h->height > 0);
    if (result && mirrored) {
      uint8_t *rows = HeapAlloc(GetProcessHeap(), 8, (size_t)stride * height);
      if (!rows) {
        DeleteObject(result);
        return 0;
      }
      object(result)->mirror.rows = rows;
    }
  }
  if (result) {
    Object *o = object(result);
    o->dib = *h;
    o->dib.size = sizeof(Header);
    o->dib.height = o->image.h;
    o->dib.bytes = stride * height;
    if (mirrored) {
      uint8_t *rows = o->mirror.rows;
      Color *colors = h->depth <= 8 ? HeapAlloc(GetProcessHeap(), 8, 256 * sizeof *colors) : NULL;
      o->mirror = (DibMirror){rows, o->image.bits, h->width, height, stride, h->depth, h->height > 0, 0, 0, colors};
      if (h->depth <= 8) {
        if (!colors) {
          DeleteObject(result);
          return 0;
        }
        wxe_dib_colors(&o->mirror, 0, table_size(h), NULL, (const Color *)((const uint8_t *)h + h->size));
        o->dib.used = 1u << h->depth;
      }
    }
    if (out)
      *out = mirrored ? (void *)o->mirror.rows : (void *)o->image.bits;
  }
  return result;
}
// Only sections with up to 8 bits have a table.
static unsigned section_colors(Handle id, unsigned first, unsigned count, Color *out, const Color *in) {
  Context *d = context(id);
  if (!d || (!out && !in)) {
    SetLastError(87);
    return 0;
  }
  return d->screen ? 0 : wxe_dib_colors(&d->selected[BITMAP]->mirror, first, count, out, in);
}
EXPORT unsigned GetDIBColorTable(Handle id, unsigned first, unsigned count, Color *out) {
  return section_colors(id, first, count, out, NULL);
}
EXPORT unsigned SetDIBColorTable(Handle id, unsigned first, unsigned count, const Color *in) {
  return section_colors(id, first, count, NULL, in);
}
#include "win32/load_colors.h"
// RT_BITMAP contains a packed DIB (without a BITMAPFILEHEADER). A 32-bit
// caller may consume alpha directly via the returned DIB section.
Handle wxe_resource_bitmap(const uint8_t *data, size_t length, int w, int h,
                           unsigned flags) {
  Header src;
  if (length < sizeof(src))
    return 0;
  __builtin_memcpy(&src, data, sizeof(src));
  int indexed = src.depth == 1 || src.depth == 4 || src.depth == 8;
  Header check = src;
  if (indexed) check.depth = 32;
  unsigned colors = src.used;
  if (indexed && !colors) colors = 1u << src.depth;
  if (!valid_dib(&check) || src.size > length || colors > (length - src.size) / 4 ||
      (indexed && colors > (1u << src.depth)))
    return 0;
  size_t offset = src.size + (size_t)colors * 4;
  int height = src.height < 0 ? -src.height : src.height;
  int stride = ((src.width * src.depth + 31) / 32) * 4;
  if ((length - offset) / stride < (size_t)height)
    return 0;
  Color palette[256];
  if (indexed) {
    for (unsigned i = 0; i < colors; ++i) {
      Color c;
      __builtin_memcpy(&c, data + src.size + i * 4, 4);
      palette[i] = c & 0xffffff;
    }
    // The palette has the bytes of a color table.
    load_colors((uint8_t *)palette, colors, data[offset] >> (8 - src.depth), flags, GetSysColor);
  }
  if (!w) w = src.width;
  if (!h) h = height;
  Header dst = {.size = sizeof(Header), .width = w, .height = h,
                .planes = 1, .depth = 32};
  if (w <= 0 || h <= 0 || !valid_dib(&dst))
    return 0;
  void *bits;
  Handle id = flags & 0x2000 ? CreateDIBSection(0, &dst, 0, &bits, 0, 0)
                             : bitmap(w, h, 0);
  if (!id)
    return 0;
  Image *im = &object(id)->image;
  for (int y = 0; y < h; ++y) {
    int sy = y * height / h;
    if (src.height > 0) sy = height - 1 - sy;
    const uint8_t *line = data + offset + sy * stride;
    Color *out = row(im, y);
    for (int x = 0; x < w; ++x) {
      int sx = x * src.width / w;
      if (indexed) {
        int bit = sx * src.depth;
        unsigned sample = (line[bit / 8] >> (8 - src.depth - bit % 8)) & ((1u << src.depth) - 1);
        if (sample >= colors) {
          DeleteObject(id);
          return 0;
        }
        out[x] = palette[sample];
        continue;
      }
      const uint8_t *p = line + sx * (src.depth / 8);
      out[x] = p[0] | p[1] << 8 | p[2] << 16 |
               (src.depth == 32 ? (uint32_t)p[3] << 24 : 0);
    }
  }
  return id;
}
static int transfer(Handle bm, unsigned start, unsigned count, void *data,
                    Header *h, unsigned usage, int write) {
  Object *o = object(bm);
  if (!o || o->kind != BITMAP || !o->image.bits || !h || h->size < 40 || usage)
    return 0;
  Image *im = &o->image;
  if (write && data && indexed(h)) {
    int height = h->height < 0 ? -h->height : h->height;
    if (start >= (unsigned)height || count > (unsigned)height - start)
      return 0;
    Header wide;
    void *rows = expand_rows(h, data, (int)count, &wide);
    int done = rows ? transfer(bm, start, count, rows, &wide, usage, 1) : 0;
    if (rows)
      HeapFree(GetProcessHeap(), 0, rows);
    return done;
  }
  wxe_dib_load(&o->mirror);
  if (!write && data && indexed(h) && o->mirror.rows && o->mirror.depth == h->depth && h->width == im->w &&
      (h->height < 0 ? -h->height : h->height) == im->h && start < (unsigned)im->h && count <= (unsigned)im->h - start) {
    const DibMirror *m = &o->mirror;
    h->used = 0;
    wxe_dib_colors(&o->mirror, 0, 256, (Color *)((uint8_t *)h + h->size), NULL);
    for (unsigned i = 0; i < count; ++i) {
      int y = h->height < 0 ? (int)(start + i) : im->h - 1 - (int)(start + i);
      __builtin_memcpy((uint8_t *)data + (size_t)i * m->stride,
                       m->rows + (size_t)m->stride * (m->bottom_up ? m->height - 1 - y : y), m->stride);
    }
    return (int)count;
  }
  if (!write && !data) {
    int depth = o->mirror.rows ? o->mirror.depth : 32;
    *h = (Header){.size = 40,
                  .width = im->w,
                  .height = im->h,
                  .planes = 1,
                  .depth = (uint16_t)depth,
                  .bytes = (uint32_t)(wxe_dib_stride(im->w, depth) * im->h)};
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
  if (write)
    wxe_dib_store(&o->mirror);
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

EXPORT Handle CreateDIBitmap(Handle dc, const Header *h, unsigned init,
                             const void *bits, const Header *info, unsigned usage) {
  if (!context(dc) || (!valid_dib(h) && !indexed(h)) || usage || (init && init != 4))
    return 0;
  int height = h->height < 0 ? -h->height : h->height;
  Handle bm = bitmap(h->width, height, 0);
  // CBM_INIT converts the source rows into a device-dependent bitmap.
  if (bm && init && SetDIBits(dc, bm, 0, height, bits, info, usage) != height) {
    DeleteObject(bm);
    return 0;
  }
  return bm;
}

enum { SRCCOPY = 0x00CC0020 };
EXPORT int StretchDIBits(Handle dc, int dx, int dy, int dw, int dh,
                         int sx, int sy, int sw, int sh, const void *bits,
                         const Header *h, unsigned usage, unsigned op) {
  Context *d = context(dc);
  if (d && bits && !usage && indexed(h)) {
    Header wide;
    void *rows = expand_rows(h, bits, h->height < 0 ? -h->height : h->height, &wide);
    int done = rows ? StretchDIBits(dc, dx, dy, dw, dh, sx, sy, sw, sh, rows, &wide, usage, op) : 0;
    if (rows)
      HeapFree(GetProcessHeap(), 0, rows);
    return done;
  }
  if (d && bits && !usage && valid_dib(h))
    RECORD(d, wxe_meta_dib(m, dc, (const int[]){dx, dy, dw, dh}, (const int[]){sx, sy, sw, sh}, bits, h, usage, op));
  Image *target = image(d);
  if (!target || !bits || usage || op != SRCCOPY || !valid_dib(h) ||
      sx < 0 || sy < 0 || sw <= 0 || sh <= 0 ||
      !limited(dx) || !limited(dy) || !limited(dw) || !limited(dh) ||
      dw <= 0 || dh <= 0)
    return 0;
  int height = h->height < 0 ? -h->height : h->height;
  if (sw > h->width - sx || sh > height - sy ||
      !map_xy(d, &dx, &dy, 0) ||
      !map_length(&dw, d->world.xx, d->window_ext.x, d->viewport_ext.x) ||
      !map_length(&dh, d->world.yy, d->window_ext.y, d->viewport_ext.y) ||
      !limited(dx) || !limited(dy) || !limited(dw) || !limited(dh) ||
      dw <= 0 || dh <= 0)
    return 0;
  Rect clip = dc_bounds(d, image_bounds(target));
  int x0 = max_i(clip.left, dx), x1 = min_i(clip.right, dx + dw);
  int y0 = max_i(clip.top, dy), y1 = min_i(clip.bottom, dy + dh);
  if (x1 <= x0 || y1 <= y0)
    return 0;
  // Sample padded rows directly, without allocating a temporary DC or image.
  int n = h->depth / 8, stride = (h->width * n + 3) & ~3;
  // Packed BGRA already matches the color DC. Preserve the high byte
  // and use the clipped source origin for unscaled presentation.
  int direct = n == 4 && dw == sw && dh == sh && !d->selected[BITMAP]->monochrome;
  for (int y = y0; y < y1; y++) {
    int v = direct ? y - dy : (int)((int64_t)(y - dy) * sh / dh);
    int src_y = sy + (h->height < 0 ? v : sh - 1 - v);
    const uint8_t *line = (const uint8_t *)bits + src_y * stride;
    Color *out = row(target, y);
    if (direct) {
      __builtin_memmove(out + x0, line + (sx + x0 - dx) * 4, (x1 - x0) * 4);
      continue;
    }
    for (int x = x0; x < x1; x++) {
      int u = sx + (int)((int64_t)(x - dx) * sw / dw);
      const uint8_t *p = line + u * n;
      Color sample = p[0] | p[1] << 8 | p[2] << 16 | (n == 4 ? (Color)p[3] << 24 : 0);
      if (d->selected[BITMAP]->monochrome)
        sample = (sample & 0xffffff) == 0xffffff ? 0xffffff : 0;
      out[x] = sample;
    }
  }
  changed(d);
  return sh;
}

static Color blend(Color source, Color dest, unsigned alpha, unsigned premult) {
  unsigned coverage = premult ? ((source >> 24) * alpha + 127) / 255 : alpha;
  unsigned result = 0;
  for (int bit = 0; bit < 32; bit += 8) { // the alpha of the target as well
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
    GFX_COUNT(GS_GDI_COPY);
  Context *d = context(id);
  RECORD(d, wxe_meta_blit(m, id, alpha >= 0, (const int[]){dx, dy, dw, dh}, src, (const int[]){sx, sy, sw, sh}, alpha >= 0 ? (unsigned)alpha << 16 | (premult ? 1u << 24 : 0) : SRCCOPY));
  Context *s = context(src);
  Image *target = image(d), *source = image(s);
  if (!target || !source || dw <= 0 || dh <= 0 || sw <= 0 || sh <= 0 ||
      !limited(dx) || !limited(dy) || !limited(sx) || !limited(sy) ||
      !limited(dw) || !limited(dh) || !limited(sw) || !limited(sh))
    return 0;
  if (!map_xy(d, &dx, &dy, 0) || !map_xy(s, &sx, &sy, 0) ||
      !map_length(&dw, d->world.xx, d->window_ext.x, d->viewport_ext.x) ||
      !map_length(&dh, d->world.yy, d->window_ext.y, d->viewport_ext.y) ||
      !map_length(&sw, s->world.xx, s->window_ext.x, s->viewport_ext.x) ||
      !map_length(&sh, s->world.yy, s->window_ext.y, s->viewport_ext.y) ||
      !limited(dx) || !limited(dy) || !limited(sx) || !limited(sy) ||
      !limited(dw) || !limited(dh) || !limited(sw) || !limited(sh) ||
      dw <= 0 || dh <= 0 || sw <= 0 || sh <= 0)
    return 0;
  int src_mono = s->selected[BITMAP]->monochrome;
  int dst_mono = d->selected[BITMAP]->monochrome;
  if (alpha >= 0 && (src_mono || dst_mono))
    return 0;
  Rect clip = dc_bounds(d, image_bounds(target));
  int x0 = max_i(clip.left, dx), x1 = min_i(clip.right, dx + dw);
  int y0 = max_i(clip.top, dy), y1 = min_i(clip.bottom, dy + dh);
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
    if (alpha < 0 && sw == dw && src_mono == dst_mono) {
      int end = min_i(x1, dx + source->w - sx);
      for (int x = max_i(x0, dx - sx); x < end; x++)
        to[x] = from[x - dx + sx];
    } else {
      for (int x = x0; x < x1; x++) {
        int u = sx + (int)((int64_t)(x - dx) * sw / dw);
        if ((unsigned)u >= (unsigned)source->w)
          continue;
        Color sample = from[u];
        if (src_mono && !dst_mono)
          sample = sample ? d->background : d->text;
        if (!src_mono && dst_mono)
          sample = (sample & 0xffffff) == s->background ? 0xffffff : 0;
        to[x] = alpha < 0 ? sample : blend(sample, to[x], (unsigned)alpha, premult);
      }
    }
  }
  release(&temp);
  changed(d);
  return 1;
}
static int raster(Handle id, int dx, int dy, int dw, int dh, Handle src, int sx, int sy, int sw, int sh, unsigned op);
EXPORT int BitBlt(Handle d, int x, int y, int w, int h, Handle s, int sx,
                  int sy, unsigned op) {
  if (op == SRCCOPY) return copy(d, x, y, w, h, s, sx, sy, w, h, -1, 0);
  return raster(d, x, y, w, h, s, sx, sy, w, h, op);
}
EXPORT int StretchBlt(Handle d, int x, int y, int w, int h, Handle s, int sx,
                      int sy, int sw, int sh, unsigned op) {
  if (op == SRCCOPY && w > 0 && h > 0 && sw > 0 && sh > 0) return copy(d, x, y, w, h, s, sx, sy, sw, sh, -1, 0);
  return raster(d, x, y, w, h, s, sx, sy, sw, sh, op);
}
EXPORT int AlphaBlend(Handle d, int x, int y, int w, int h, Handle s, int sx,
                      int sy, int sw, int sh, unsigned flags) {
  return !(flags & 0xfe00ffffu) && copy(d, x, y, w, h, s, sx, sy, sw, sh,
                                        (flags >> 16) & 255, flags >> 24);
}
EXPORT int GetStretchBltMode(Handle id) {
  Context *d = context(id);
  return d ? d->stretch : 0;
}
EXPORT int SetStretchBltMode(Handle id, int mode) {
  Context *d = context(id);
  if (!d || mode < 1 || mode > 4)
    return 0;
  RECORD_STATE(d, 21, mode);
  int old = d->stretch;
  d->stretch = mode;
  return old;
}
// Only retain the source handle for GetObject. Raster storage belongs
// to the brush, independent of subsequent bitmap changes and deletion.
EXPORT Handle CreatePatternBrush(Handle bitmap_id) {
  Object *bm = object(bitmap_id);
  if (!bm || bm->kind != BITMAP || !bm->image.bits)
    return 0;
  Object *brush = make(BRUSH);
  if (!brush)
    return 0;
  wxe_dib_load(&bm->mirror);
  Image *tile = &brush->image;
  if (!allocate(tile, bm->image.w, bm->image.h, bm->image.bottom_up)) {
    brush->kind = NONE;
    return 0;
  }
  for (int i = 0; i < tile->w * tile->h; ++i)
    tile->bits[i] = bm->image.bits[i];
  brush->monochrome = bm->monochrome;
  brush->pattern_source = bitmap_id;
  return brush->id;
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
static Color dc_color(Context *d, Object *obj) {
  return obj == &objects[18] ? d->dc_brush : obj == &objects[19] ? d->dc_pen : brush_color(obj);
}
EXPORT Color GetDCBrushColor(Handle id) {
  Context *d = context(id);
  return d ? swap_rb(d->dc_brush) : UINT32_MAX;
}
EXPORT Color GetDCPenColor(Handle id) {
  Context *d = context(id);
  return d ? swap_rb(d->dc_pen) : UINT32_MAX;
}
EXPORT Color SetDCBrushColor(Handle id, Color value) {
  Context *d = context(id);
  if (!d)
    return UINT32_MAX;
  Color before = d->dc_brush;
  d->dc_brush = swap_rb(value);
#ifndef WXE_HOST_TEST
  if (d->recorder && d->selected[BRUSH] == &objects[18]) wxe_meta_select(d->recorder, id, objects[18].id);
#endif
  return swap_rb(before);
}
EXPORT Color SetDCPenColor(Handle id, Color value) {
  Context *d = context(id);
  if (!d)
    return UINT32_MAX;
  Color before = d->dc_pen;
  d->dc_pen = swap_rb(value);
#ifndef WXE_HOST_TEST
  if (d->recorder && d->selected[PEN] == &objects[19]) wxe_meta_select(d->recorder, id, objects[19].id);
#endif
  return swap_rb(before);
}
static int tile_position(int coordinate, int origin, int extent) {
  int mod = ((int64_t)coordinate - origin) % extent;
  return mod < 0 ? mod + extent : mod;
}

static void brush_fill(Context *d, Image *im, Object *brush, Rect clip, int l, int t, int r, int b) {
  l = max_i(l, clip.left);
  t = max_i(t, clip.top);
  r = min_i(r, clip.right);
  b = min_i(b, clip.bottom);
  if (l >= r || t >= b)
    return;
  if (!brush->pattern_source) {
    Color rgb = dc_color(d, brush);
    if (d->selected[BITMAP]->dib.depth != 32) {
      fill(im, l, t, r, b, rgb);
      return;
    }
    // COLORREF supplies only RGB. Keep the reserved byte in BI_RGB
    // sections that also serve as the caller's compositing buffers.
    for (int y = t; y < b; ++y) {
      Color *dst = row(im, y);
      for (int x = l; x < r; ++x)
        dst[x] = (dst[x] & 0xff000000u) | rgb;
    }
    return;
  }
  Image *tile = &brush->image;
  int start = tile_position(l, d->brush_origin.x, tile->w);
  int v = tile_position(t, d->brush_origin.y, tile->h);
  for (int y = t; y < b; ++y) {
    Color *dst = row(im, y), *src = row(tile, v);
    int u = start;
    for (int x = l; x < r; ++x) {
      Color c = src[u];
      if (brush->style == 2) { // hatch lines over an optional background
        if (c || d->bk_mode == 2) dst[x] = c ? brush->color : d->background;
      } else
        dst[x] = brush->monochrome ? (c ? d->background : d->text) : c;
      if (++u == tile->w)
        u = 0;
    }
    if (++v == tile->h)
      v = 0;
  }
}
#include "gdi_rop.h"

// USER32 icons carry straight ARGB pixels. Clip in device coordinates
// without shifting the original sampling origin, as for StretchBlt.
int wxe_draw_icon(Handle id, int x, int y, int width, int height, Handle brush,
                  unsigned planes, const Color *pixels, unsigned sw, unsigned sh) {
  Context *d = context(id);
  Image *im = image(d);
  Object *b = brush ? object(brush) : NULL;
  if (!im || !pixels || !sw || !sh || (brush && (!b || b->kind != BRUSH)) ||
      width <= 0 || height <= 0 || !limited(x) || !limited(y) ||
      !limited(width) || !limited(height))
    return 0;
  Rect r = {x, y, x + width, y + height};
  if (!map_bounds(d, &r, 0) || r.left >= r.right || r.top >= r.bottom)
    return 0;
  Rect clip = restrict_bounds(r, dc_bounds(d, image_bounds(im)));
  if (clip.left >= clip.right || clip.top >= clip.bottom)
    return 1;
  if (b && b->style != 5)
    brush_fill(d, im, b, clip, r.left, r.top, r.right, r.bottom);
  for (int j = clip.top; j < clip.bottom; ++j) {
    Color *dst = row(im, j);
    unsigned sy = ((int64_t)j - r.top) * sh / ((int64_t)r.bottom - r.top);
    for (int i = clip.left; i < clip.right; ++i) {
      unsigned sx = ((int64_t)i - r.left) * sw / ((int64_t)r.right - r.left);
      Color src = pixels[sy * sw + sx];
      unsigned alpha = src >> 24;
      if (planes == 1) dst[i] = alpha ? 0 : 0xffffff;
      else if (planes == 2) dst[i] = src;
      else if (alpha) {
        unsigned a = alpha + ((dst[i] >> 24) * (255 - alpha) + 127) / 255;
        dst[i] = (a << 24) | blend(src, dst[i], alpha, 0);
      }
    }
  }
  changed(d);
  return 1;
}

static int fillrect_part(Handle id, const Rect *r, Handle brush) {
  Context *d = context(id);
  RECORD(d, r && object(brush) ? wxe_meta_fill(m, id, (const int *)r, brush) : 0);
  Image *im = image(d);
  Object *b = object(brush);
  if (!im || !r || !b || b->kind != BRUSH)
    return 0;
  Rect mapped = *r;
  if (!map_bounds(d, &mapped, 0))
    return 0;
  r = &mapped;
  if (b->style != 5)
    brush_fill(d, im, b, dc_bounds(d, image_bounds(im)), r->left, r->top, r->right, r->bottom);
  changed(d);
  return 1;
}
EXPORT int FillRect(Handle id, const Rect *r, Handle brush) {
  Context *d = context(id);
  ClipWalk walk = {0};
  int ok = 0;
  while (d && clip_next(&d->hole, &d->app_clip, &d->clipped, &walk)) ok |= fillrect_part(id, r, brush);
  return ok;
}
EXPORT int FrameRect(Handle id, const Rect *r, Handle brush) {
  Context *d = context(id);
#ifndef WXE_HOST_TEST
  if (d && d->recorder) {
    if (!r || !object(brush)) return 0;
    const Rect edges[] = {{r->left, r->top, r->right, r->top + 1}, {r->left, r->bottom - 1, r->right, r->bottom},
                          {r->left, r->top, r->left + 1, r->bottom}, {r->right - 1, r->top, r->right, r->bottom}};
    for (int i = 0; i < 4; ++i) if (!wxe_meta_fill(d->recorder, id, (const int *)&edges[i], brush)) return 0;
    return 1;
  }
#endif
  Image *im = image(d);
  Object *b = object(brush);
  if (!im || !r || !b || b->kind != BRUSH || r->left >= r->right ||
      r->top >= r->bottom)
    return 0;
  Rect mapped = *r;
  if (!map_bounds(d, &mapped, 0))
    return 0;
  r = &mapped;
  if (b->style == 5)
    return 1;
  Rect clip = dc_bounds(d, image_bounds(im));
  brush_fill(d, im, b, clip, r->left, r->top, r->right, r->top + 1);
  brush_fill(d, im, b, clip, r->left, r->bottom - 1, r->right, r->bottom);
  brush_fill(d, im, b, clip, r->left, r->top, r->left + 1, r->bottom);
  brush_fill(d, im, b, clip, r->right - 1, r->top, r->right, r->bottom);
  changed(d);
  return 1;
}
static Color *pixel(Context *d, int x, int y) {
  Image *im = image(d);
  if (!im || !map_xy(d, &x, &y, 0))
    return NULL;
  Rect clip = dc_bounds(d, image_bounds(im));
  return x >= clip.left && x < clip.right && y >= clip.top && y < clip.bottom ? row(im, y) + x : NULL;
}
EXPORT Color GetPixel(Handle id, int x, int y) {
  Color *p = pixel(context(id), x, y);
  return p ? swap_rb(*p) : UINT32_MAX;
}
EXPORT Color SetPixel(Handle id, int x, int y, Color color) {
  Context *d = context(id);
  RECORD(d, wxe_meta_shape(m, id, 15, (const int[]){x, y, (int)color}, 3, (const int[]){x, y, x + 1, y + 1}) ? color & 0xffffff : UINT32_MAX);
  Color *p = pixel(d, x, y);
  if (!p)
    return UINT32_MAX;
  *p = swap_rb(color);
  changed(d);
  return color & 0xffffff;
}
EXPORT int SetPixelV(Handle id, int x, int y, Color color) { return SetPixel(id, x, y, color) != (Color)-1; }
EXPORT int SetROP2(Handle id, int mode) {
  Context *d = context(id);
  if (!d || mode < 1 || mode > 16)
    return 0;
  RECORD_STATE(d, 20, mode);
  int old = d->rop;
  d->rop = mode;
  return old;
}
EXPORT int GetROP2(Handle id) {
  Context *d = context(id);
  return d ? d->rop : 0;
}
EXPORT int MoveToEx(Handle id, int x, int y, Point *prev) {
  Context *d = context(id);
  if (!d)
    return 0;
  RECORD_STATE(d, 27, x, y);
  if (prev)
    *prev = d->pos;
  d->pos = (Point){x, y};
  return 1;
}
EXPORT int LineTo(Handle id, int x, int y) {
  Context *d = context(id);
#ifndef WXE_HOST_TEST
  if (d && d->recorder) {
    int box[4] = {min_i(d->pos.x, x), min_i(d->pos.y, y), max_i(d->pos.x, x) + 1, max_i(d->pos.y, y) + 1};
    d->pos = (Point){x, y};
    return wxe_meta_shape(d->recorder, id, 54, (const int[]){x, y}, 2, box);
  }
#endif
  Image *im = image(d);
  if (!im || !limited(d->pos.x) || !limited(d->pos.y) || !limited(x) ||
      !limited(y))
    return 0;
  Point start = d->pos, end = {x, y};
  if (!map_xy(d, &start.x, &start.y, 0) || !map_xy(d, &end.x, &end.y, 0) ||
      !limited(start.x) || !limited(start.y) || !limited(end.x) || !limited(end.y))
    return 0;
  Object *pen = d->selected[PEN];
  raster_stroke(im, dc_bounds(d, image_bounds(im)), start, end, pen->style, pen->width, dc_color(d, pen), d->rop);
  d->pos = (Point){x, y};
  changed(d);
  return 1;
}
static int rectangle_part(Handle id, int l, int t, int r, int b) {
  Context *d = context(id);
  RECORD(d, wxe_meta_shape(m, id, 43, (const int[]){l, t, r - 1, b - 1}, 4, (const int[]){min_i(l, r), min_i(t, b), max_i(l, r), max_i(t, b)}));
  Image *im = image(d);
  Rect bounds = {l, t, r, b};
  if (!im || !map_bounds(d, &bounds, 0))
    return 0;
  l = bounds.left;
  t = bounds.top;
  r = bounds.right;
  b = bounds.bottom;
  if (l >= r || t >= b || !limited(l) || !limited(t) || !limited(r) ||
      !limited(b))
    return 0;
  Object *brush = d->selected[BRUSH];
  Object *pen = d->selected[PEN];
  Rect clip = dc_bounds(d, image_bounds(im));
  if (brush->style != 5)
    brush_fill(d, im, brush, clip, l, t, r, b);
  raster_rectangle(im, clip, l, t, r, b, 0, 0, pen->style,
                   pen->width, dc_color(d, pen), d->rop);
  changed(d);
  return 1;
}
EXPORT int Rectangle(Handle id, int l, int t, int r, int b) {
  Context *d = context(id);
  ClipWalk walk = {0};
  int ok = 0;
  while (d && clip_next(&d->hole, &d->app_clip, &d->clipped, &walk)) ok |= rectangle_part(id, l, t, r, b);
  return ok;
}

#include "gdi_shapes.h"

EXPORT unsigned GetLayout(Handle id) {
  // WXE currently only implements the standard left-to-right mapping.
  return context(id) ? 0 : UINT32_MAX;
}
EXPORT unsigned SetLayout(Handle id, unsigned layout) {
  if (!context(id)) return UINT32_MAX;
  if (!layout) return 0;
  SetLastError(50);
  return UINT32_MAX;
}
EXPORT int SaveDC(Handle id) {
  Context *d = context(id);
  if (!d) return 0;
  int level = d->saved ? d->saved->level + 1 : 1;
  SavedDC *frame = level <= 1024 ? HeapAlloc(GetProcessHeap(), 0, sizeof(*frame)) : NULL;
  if (!frame) {
    SetLastError(8);
    return 0;
  }
  frame->state = *d;
  frame->level = level;
  for (unsigned i = PEN; i <= PALETTE; ++i)
    __atomic_add_fetch(&d->selected[i]->refs, 1, __ATOMIC_RELAXED);
  d->saved = frame;
#ifndef WXE_HOST_TEST
  if (d->recorder) wxe_meta_state(d->recorder, 33, NULL, 0);
#endif
  return level;
}
EXPORT int RestoreDC(Handle id, int index) {
  Context *d = context(id);
  if (!d || !d->saved || !index) return 0;
  int top = d->saved->level;
  int target = index < 0 ? top + index + 1 : index;
  if (target < 1 || target > top) return 0;
  RECORD_STATE(d, 34, target - top - 1); // counted from the newest
  discard_states(d, target + 1);
  SavedDC *frame = d->saved;
  // Surface damage and native window clipping are not saved GDI attributes.
  frame->state.dirty = d->dirty;
  frame->state.window_bounds = d->window_bounds;
  frame->state.shaped = d->shaped;
  release_selection(d);
  *d = frame->state;
  HeapFree(GetProcessHeap(), 0, frame);
  return 1;
}
EXPORT unsigned GetTextAlign(Handle id) {
  Context *d = context(id);
  return d ? d->text_align : UINT32_MAX;
}
EXPORT unsigned SetTextAlign(Handle id, unsigned value) {
  Context *d = context(id);
  if (!d || (value & ~0x11fu)) return UINT32_MAX;
  RECORD_STATE(d, 22, (int)value);
  unsigned old = d->text_align;
  d->text_align = value;
  return old;
}
EXPORT Color GetTextColor(Handle id) {
  Context *d = context(id);
  return d ? swap_rb(d->text) : UINT32_MAX;
}
EXPORT Color GetBkColor(Handle id) {
  Context *d = context(id);
  return d ? swap_rb(d->background) : UINT32_MAX;
}
EXPORT int GetBkMode(Handle id) {
  Context *d = context(id);
  return d ? d->bk_mode : 0;
}
EXPORT Color SetTextColor(Handle id, Color value) {
  Context *d = context(id);
  if (!d)
    return UINT32_MAX;
  RECORD_STATE(d, 24, (int)value);
  Color old = d->text;
  d->text = swap_rb(value);
  return swap_rb(old);
}
EXPORT Color SetBkColor(Handle id, Color value) {
  Context *d = context(id);
  if (!d)
    return UINT32_MAX;
  RECORD_STATE(d, 25, (int)value);
  Color old = d->background;
  d->background = swap_rb(value);
  return swap_rb(old);
}
EXPORT int SetBkMode(Handle id, int mode) {
  Context *d = context(id);
  if (!d || (mode != 1 && mode != 2))
    return 0;
  RECORD_STATE(d, 18, mode);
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
  int measure = box && flags & 0x400; // needs no pixels
  if (!d || (!im && !measure) || !s || count < -1 || count > 65535)
    return 0;
  Rect mapped;
  if (box && !(flags & 0x400)) {
    mapped = *box;
    if (!map_bounds(d, &mapped, 0))
      return 0;
    box = &mapped;
  } else if (!box && !map_xy(d, &x, &y, 0)) {
    return 0;
  }
  const uint16_t *ws = s;
  const uint8_t *bs = s;
  if (count == -1) {
    count = 0;
    while (count < 65535 && (wide ? ws[count] : bs[count]))
      count++;
  }
  if (measure) {
    int lines = 1, units = 0, widest = 0;
    for (int i = 0; i < count; ++i) {
      unsigned c = wide ? ws[i] : bs[i];
      if (c == '\n' && !(flags & 0x20)) ++lines, units = 0;
      else if (c != '\r') ++units;
      widest = max_i(widest, units);
    }
    box->right = box->left + widest * 8;
    box->bottom = box->top + lines * 16;
    return lines * 16;
  }
  Rect clip = dc_bounds(d, image_bounds(im));
  if (box) {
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
typedef struct {
  int height, ascent, descent, internal, external, average, maximum, weight, overhang, aspect_x, aspect_y;
  uint16_t first, last, fallback, space;
  uint8_t italic, underlined, struck, family, charset, pad[3];
} TextMetrics;
_Static_assert(sizeof(TextMetrics) == 60, "TEXTMETRICW");
EXPORT Handle CreateFontW(int height, int width, int escapement, int orientation, int weight,
                          unsigned italic, unsigned underline, unsigned strike, unsigned charset,
                          unsigned output, unsigned clip, unsigned quality, unsigned pitch,
                          const uint16_t *face) {

  // Programs measure with fonts of 2048 and more units per em.
  if (height < -65535 || height > 65535 || width < 0 || width > 65535 || escapement || orientation)
    return 0;
  Object *o = make(FONT);
  if (!o)
    return 0;
  o->height = height < 0 ? -height : height;
  o->width = width;
  o->weight = weight;
  o->italic = italic;
  o->underline = underline;
  o->strikeout = strike;
  o->charset = charset;
  o->requested_height = height;
  o->output = output;
  o->clip = clip;
  o->quality = quality;
  o->pitch = pitch;
  for (int i = 0; face && i < 31 && face[i]; ++i)
    o->face[i] = face[i];
  return o->id;
}
int wxe_font_height(Handle id) {
  Object *o = object(id);
  if (!id) return 13;
  return o && o->kind == FONT ? (o->height ? o->height : 16) : 0;
}
static int fixed_object(const Object *);
typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
#ifndef WXE_HOST_TEST
IMPORT void *malloc(size_t);
IMPORT void free(void *);
IMPORT Handle CreateFileW(const uint16_t *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
IMPORT int GetFileSizeEx(Handle, uint64_t *);
IMPORT int SetFilePointerEx(Handle, int64_t, uint64_t *, unsigned);
IMPORT int ReadFile(Handle, void *, unsigned, unsigned *, void *);
IMPORT int CloseHandle(Handle);

#include "win32/private_font_store.h"
#include "win32/private_font_files.h"

EXPORT int AddFontResourceExW(const u16 *path, u32 flags, void *reserved) {
  if (!(flags & 0x10)) {
    SetLastError(87);
    return 0;
  }
  return add_file_font(path, flags, reserved);
}
EXPORT int RemoveFontResourceExW(const u16 *path, u32 flags, void *reserved) {
  if (!(flags & 0x10)) {
    SetLastError(87);
    return 0;
  }
  return remove_file_font(path, flags, reserved);
}

#include "font_file.h"
unsigned wxe_fixed_data(uint32_t, uint32_t, void *, unsigned);
EXPORT unsigned GetFontData(Handle dc, uint32_t tag, uint32_t offset,
                            void *out, unsigned count) {
  Context *d = context(dc);
  if (!d) return UINT32_MAX;
  Object *font = d->selected[FONT];
  if (font && font->face[0]) {
    int matched;
    unsigned size = private_data(font->face, tag, offset, out, count, &matched);
    if (matched) return out && !count && size != UINT32_MAX ? 0 : size;
  }
  if (fixed_object(font)) return wxe_fixed_data(tag, offset, out, count);
  return wxe_font_data(tag, offset, out, count);
}
#endif

// GetObject keeps the logical request. GetTextFace names the physical family.
static const char mono_family[] = "JetBrains Mono NL";
static int text_face(Handle id, int count, void *out, int wide) {
  Context *d = context(id);
  if (!d) {
    SetLastError(6);
    return 0;
  }
  int fixed = fixed_object(d->selected[FONT]);
  const char *family = fixed ? mono_family : "Inter";
  int length = fixed ? sizeof mono_family : sizeof "Inter";
  if (!out) return length;
  if (count < 1) return 0;
  int n = min_i(count, length);
  for (int i = 0; i < n; ++i) {
    char c = i == n - 1 ? 0 : family[i];
    if (wide) ((uint16_t *)out)[i] = c;
    else ((char *)out)[i] = c;
  }
  return wide ? n : n - 1;
}
EXPORT int GetTextFaceW(Handle id, int count, uint16_t *out) {
  return text_face(id, count, out, 1);
}
EXPORT int GetTextFaceA(Handle id, int count, char *out) {
  return text_face(id, count, out, 0);
}
int wxe_has_fixed_face(void);
void wxe_gdi_signature(int, uint32_t *);
const uint16_t *wxe_family_name(unsigned, const uint16_t *, int *);
EXPORT int GetTextCharsetInfo(Handle id, uint32_t *signature, unsigned flags) {
  Context *d = context(id);
  if (!d || flags) {
    SetLastError(d ? 87 : 6);
    return 1; // DEFAULT_CHARSET
  }
  if (signature) wxe_gdi_signature(fixed_object(d->selected[FONT]), signature);
  unsigned charset = d->selected[FONT]->charset;
  return charset == 1 ? 0 : (int)charset;
}
EXPORT int GetTextCharset(Handle id) {
  return GetTextCharsetInfo(id, NULL, 0);
}
#include "fixed_font.h"
static int fixed_object(const Object *o) {
  enum { OEM_FIXED = 10, ANSI_FIXED = 11, SYSTEM_FIXED = 16 };
  return (o == &objects[OEM_FIXED] || o == &objects[ANSI_FIXED] || o == &objects[SYSTEM_FIXED] ||
          fixed_font(o->face, o->pitch)) && wxe_has_fixed_face();
}
int wxe_fixed_size(Handle dc) {
  const Context *d = context(dc);
  return d && fixed_object(d->selected[FONT]) ? fixed_metrics(d->selected[FONT]->requested_height).size : 0;
}
int wxe_fixed_width(Handle dc) {
  const Context *d = context(dc);
  return d && fixed_object(d->selected[FONT]) ? fixed_metrics(d->selected[FONT]->requested_height).width : 0;
}
static void fixed_text_metrics(TextMetrics *m, int height) {
  FixedFont f = fixed_metrics(height);
  m->ascent = f.ascent, m->descent = f.descent, m->height = f.ascent + f.descent;
  m->internal = m->height - f.size;
  m->average = m->maximum = f.width;
  m->family = 0x36; // FF_MODERN without TMPF_FIXED_PITCH, which means variable
}
EXPORT int GetTextMetricsW(Handle id, TextMetrics *m) {
  Context *d = context(id);
  if (!d || !m)
    return 0;
  Object *o = d->selected[FONT];
  int h = o->height ? o->height : 16;
  int w = o->height && o->width ? o->width : (h + 1) / 2;
  int descent = (h * 3 + 8) / 16;
  *m = (TextMetrics){.height = h, .ascent = h - descent, .descent = descent,
                     .average = w, .maximum = w, .weight = o->weight ? o->weight : 400,
                     .aspect_x = 1, .aspect_y = 1, .first = ' ', .last = 0xfffd, .fallback = '?',
                     .space = ' ', .italic = o->italic, .underlined = o->underline,
                     .struck = o->strikeout, .family = 0x27, .charset = o->charset};
  if (fixed_object(o)) fixed_text_metrics(m, o->requested_height);
  return 1;
}
#include "textmetrics.h"

// The two Win64 OUTLINETEXTMETRIC layouts differ by four bytes at
// PANOSE. Both align the four byte offsets to an eight-byte boundary.
typedef struct {
  uint8_t filler, panose[10];
  unsigned selection, type;
  int rise, run, angle;
  unsigned em;
  int ascent, descent;
  unsigned gap, cap, xheight;
  Rect box;
  int mac_ascent, mac_descent;
  unsigned mac_gap, min_ppem;
  Point sub_size, sub_offset, super_size, super_offset;
  unsigned strike_size;
  int strike_pos, underline_size, underline_pos;
} OutlineBody;
typedef struct { unsigned size; TextMetrics metrics; OutlineBody body; Handle names[4]; } OutlineW;
typedef struct { unsigned size; TextMetricsA metrics; OutlineBody body; Handle names[4]; } OutlineA;
_Static_assert(sizeof(OutlineW) == 232 && sizeof(OutlineA) == 232, "Win64 OUTLINETEXTMETRIC");
_Static_assert(offsetof(OutlineW, names) == 200 && offsetof(OutlineA, names) == 200, "font name offsets");

#include "gdi_mono_metrics.h"
static int font_units(int units, int em) {
  return (units * em + (units < 0 ? -1024 : 1024)) / 2048;
}
static unsigned outline_metrics(Handle id, unsigned bytes, void *out, int wide) {
  static const char *const regular[] = {"Inter", "Inter", "Regular", "Inter"};
  static const char *const mono[] = {mono_family, mono_family, "Regular", "JetBrains Mono NL Regular"};
  union { OutlineW w; OutlineA a; uint8_t data[384]; } result = {0};
  TextMetrics tm;
  if (!GetTextMetricsW(id, &tm)) return 0;
  Object *font = context(id)->selected[FONT];
  // Inter Regular: head, hhea, OS/2 and post. A negative LOGFONT
  // height specifies an em size, a positive height the full cell.
  int em = font->requested_height < 0 ? tm.height : (tm.height * 2048 + 1239) / 2478;
  OutlineBody body = {
      .selection = 64, .rise = 1, .em = 2048,
      .ascent = font_units(1984, em), .descent = font_units(-494, em),
      .cap = font_units(1490, em), .xheight = font_units(1118, em),
      .box = {font_units(-1513, em), font_units(2269, em),
              font_units(5290, em), font_units(-660, em)},
      .mac_ascent = font_units(1984, em), .mac_descent = font_units(-494, em), .min_ppem = 3,
      .sub_size = {font_units(1331, em), font_units(1229, em)},
      .sub_offset = {0, font_units(154, em)},
      .super_size = {font_units(1331, em), font_units(1229, em)},
      .super_offset = {0, font_units(717, em)},
      .strike_size = font_units(140, em), .strike_pos = font_units(671, em),
      .underline_size = font_units(140, em), .underline_pos = font_units(-348, em)};
  const char *const *names = fixed_object(font) ? mono : regular;
#ifndef WXE_HOST_TEST
  if (names == mono && !mono_outline(&body, tm.height - tm.internal)) return 0;
#endif
  if (wide) {
    result.w.metrics = tm;
    result.w.body = body;
  } else {
    if (!GetTextMetricsA(id, &result.a.metrics)) return 0;
    result.a.body = body;
  }
  unsigned size = sizeof(OutlineW);
  Handle *offsets = wide ? result.w.names : result.a.names;
  for (unsigned i = 0; i < 4; ++i) {
    unsigned start = size;
    const char *name = names[i];
    do {
      result.data[size++] = *name;
      if (wide) result.data[size++] = 0;
    } while (*name++);
    offsets[i] = size <= bytes ? start : 0;
  }
  if (!out) return size;
  if (bytes < sizeof(OutlineW)) return 0;
  if (bytes < size) size = bytes;
  if (wide) result.w.size = size;
  else result.a.size = size;
  __builtin_memcpy(out, result.data, size);
  return size;
}
EXPORT unsigned GetOutlineTextMetricsW(Handle id, unsigned bytes, void *out) {
  return outline_metrics(id, bytes, out, 1);
}
EXPORT unsigned GetOutlineTextMetricsA(Handle id, unsigned bytes, void *out) {
  return outline_metrics(id, bytes, out, 0);
}


EXPORT Color GetNearestColor(Handle id, Color color) {
  // Avoid allocating a backing surface just to query a display's format.
  Context *d = &contexts[id % DCS];
  if (!id || (d->id != id && !is_display_dc(id))) {
    SetLastError(6);
    return UINT32_MAX;
  }
  if (d->id == id && !d->screen && !d->window) {
    Object *bitmap = d->selected[BITMAP];
    if (bitmap == &objects[DEFAULT_BITMAP] || bitmap->monochrome) {
      // The midpoint between black and white in RGB space is R+G+B = 382.5.
      unsigned sum = (color & 255) + ((color >> 8) & 255) + ((color >> 16) & 255);
      return sum >= 383 ? 0xffffff : 0;
    }
  }
  return color & 0xffffff;
}

// HRGNs share the generation and deletion rules of GDI objects. They
// are not a DC selection slot. Keep empty regions in canonical form.
static Rect *region(Handle id) {
  Object *o = object(id);
  if (!o || o->kind != REGION) {
    SetLastError(6);
    return NULL;
  }
  return &o->bounds;
}
static int region_coord(int64_t v) {
  return v >= -0x4000000 && v < 0x4000000;
}
EXPORT int SetRectRgn(Handle id, int x1, int y1, int x2, int y2) {
  Rect *r = region(id);
  if (!r)
    return 0;
  if (!region_coord(x1) || !region_coord(x2) || !region_coord(y1) || !region_coord(y2)) {
    SetLastError(87);
    return 0;
  }
  Object *o = object(id);
  if (o->parts)
    HeapFree(GetProcessHeap(), 0, o->parts);
  o->parts = NULL;
  o->part_count = 0;
  *r = x1 == x2 || y1 == y2 ? (Rect){0}
       : (Rect){min_i(x1, x2), min_i(y1, y2), max_i(x1, x2), max_i(y1, y2)};
  return 1;
}
// Snapshot without validating. The kernel returns count + 1 and never
// copies a partial list. A second call can therefore safely race repaint.
static int update_region(Handle hwnd, Object *dest, Rect *bounds) {
  Rect one, *parts = &one;
  int status = WxeUpdateRegion(hwnd, parts, 1);
  if (status > 2) {
    parts = HeapAlloc(GetProcessHeap(), 8, 2048 * sizeof(Rect));
    if (!parts) {
      SetLastError(8);
      return 0;
    }
    status = WxeUpdateRegion(hwnd, parts, 2048);
  }
  if (status <= 0 || status > 2049) {
    if (parts != &one)
      HeapFree(GetProcessHeap(), 0, parts);
    return 0;
  }
  Rect box = status > 1 ? parts[0] : (Rect){0};
  for (int i = 1; i < status - 1; ++i) {
    box.left = min_i(box.left, parts[i].left);
    box.top = min_i(box.top, parts[i].top);
    box.right = max_i(box.right, parts[i].right);
    box.bottom = max_i(box.bottom, parts[i].bottom);
  }
  if (bounds)
    *bounds = box;
  if (dest) {
    if (dest->parts)
      HeapFree(GetProcessHeap(), 0, dest->parts);
    dest->bounds = box;
    dest->parts = status > 2 ? parts : NULL;
    dest->part_count = status > 2 ? status - 1 : 0;
  }
  if (parts != &one && (!dest || status <= 2))
    HeapFree(GetProcessHeap(), 0, parts);
  return min_i(status, 3);
}
EXPORT int GetUpdateRgn(Handle hwnd, Handle id, int erase) {
  (void)erase;
  return region(id) ? update_region(hwnd, object(id), NULL) : 0;
}
EXPORT int GetUpdateRect(Handle hwnd, Rect *rect, int erase) {
  (void)erase;
  return update_region(hwnd, NULL, rect) > 1;
}
EXPORT Handle CreateRectRgn(int x1, int y1, int x2, int y2) {
  Object *o = make(REGION);
  if (!o) {
    SetLastError(8);
    return 0;
  }
  if (!SetRectRgn(o->id, x1, y1, x2, y2)) {
    DeleteObject(o->id);
    return 0;
  }
  return o->id;
}
EXPORT Handle CreateRectRgnIndirect(const Rect *r) {
  return r ? CreateRectRgn(r->left, r->top, r->right, r->bottom) : 0;
}
IMPORT int WxeWindowRegion(Handle, unsigned, uint64_t, uint64_t);
EXPORT int SetWindowRgn(Handle hwnd, Handle id, int redraw) {
  Rect *r = id ? region(id) : NULL;
  if (id && !r)
    return 0;
  if (!hwnd || hwnd > UINT32_MAX) {
    SetLastError(1400);
    return 0;
  }
  Context *dc = context(hwnd);
  if (!dc || !dc->window) {
    SetLastError(1400);
    return 0;
  }
  uint64_t tl = r ? (unsigned)r->left | ((uint64_t)(unsigned)r->top << 32) : 0;
  uint64_t br = r ? (unsigned)r->right | ((uint64_t)(unsigned)r->bottom << 32) : 0;
  if (!WxeWindowRegion(hwnd, (!!id) | (!!redraw << 1), tl, br)) {
    SetLastError(50);
    return 0;
  }
  dc->shaped = !!r;
  dc->window_bounds = r ? *r : (Rect){0};
  // The host owns an immutable copy. Retire the transferred GDI handle
  // immediately so callers cannot change the active mask or free it twice.
  if (id)
    DeleteObject(id);
  return 1;
}
EXPORT int GetWindowRgn(Handle hwnd, Handle id) {
  Context *dc = hwnd && hwnd <= UINT32_MAX ? context(hwnd) : NULL;
  if (!dc || !dc->window) {
    SetLastError(1400);
    return 0;
  }
  // An unshaped window has no region to return. A deliberately empty
  // window region is distinct and replaces the caller's region.
  if (!dc->shaped) return 0;
  Rect r = dc->window_bounds;
  if (!SetRectRgn(id, r.left, r.top, r.right, r.bottom)) return 0;
  return r.left == r.right || r.top == r.bottom ? 1 : 2;
}
// WXE supports MM_TEXT and rectangular window regions. Preserve unclamped
// region edges on the DC, as the client area can grow after SetWindowRgn.
EXPORT int GetClipBox(Handle id, Rect *out) {
  if (!out) {
    SetLastError(87);
    return 0;
  }
  Rect box;
  if (id == UINT32_MAX && WxeGetSurface(0) == id) {
    box = screen_rect(); // display before the first window
  } else {
    Context *dc = context(id);
    if (!dc) {
      SetLastError(6);
      return 0;
    }
    if (dc->window || dc->target) {
      if (!GetClientRect(dc->target ? dc->target : id, &box))
        return 0;
    } else if (dc->screen) {
      box = screen_rect();
#ifndef WXE_HOST_TEST
    } else if (dc->recorder) {
      int size[2];
      wxe_meta_size(dc->recorder, size);
      box = (Rect){0, 0, size[0], size[1]};
#endif
    } else {
      Object *bm = dc->selected[BITMAP];
      // The initial monochrome bitmap is logical, with no pixel allocation.
      box = bm == stock(DEFAULT_BITMAP) ? (Rect){0, 0, 1, 1}
                                        : (Rect){0, 0, bm->image.w, bm->image.h};
    }
    box = dc_bounds(dc, box);
    if (!map_bounds(dc, &box, 1))
      return 0;
  }
  if (box.left >= box.right || box.top >= box.bottom) {
    *out = (Rect){0};
    return 1;
  }
  *out = box;
  return 2;
}
// The WXE mapping modes are axis-aligned. GetClipBox already converts
// the intersection of the window and application clips to logical units.
EXPORT int RectVisible(Handle id, const Rect *rect) {
  Rect clip;
  if (!rect || GetClipBox(id, &clip) != 2) return 0;
  Rect r = restrict_bounds(*rect, clip);
  return r.left < r.right && r.top < r.bottom;
}
EXPORT int PtVisible(Handle id, int x, int y) {
  Rect clip;
  if (!GetClipBox(id, &clip)) return -1;
  return x >= clip.left && x < clip.right && y >= clip.top && y < clip.bottom;
}
EXPORT int SelectClipRgn(Handle id, Handle rgn) {
  Context *dc = context(id);
  if (!dc) {
    SetLastError(6);
    return 0;
  }
  Rect *r = rgn ? region(rgn) : NULL;
  if (rgn && !r)
    return 0;
#ifndef WXE_HOST_TEST
  if (dc->recorder && !wxe_meta_region(dc->recorder, rgn, 5)) return 0;
#endif
  dc->clipped = !!r;
  dc->app_clip = r ? *r : (Rect){0};
  dc->hole.set = 0;
  Rect box;
  return GetClipBox(id, &box);
}
EXPORT int IntersectClipRect(Handle id, int left, int top, int right, int bottom) {
  Context *dc = context(id);
  if (!dc) {
    SetLastError(6);
    return 0;
  }
  if (!region_coord(left) || !region_coord(top) || !region_coord(right) || !region_coord(bottom)) {
    SetLastError(87);
    return 0;
  }
  // Either corner may come first. Normalize the input only: a disjoint
  // intersection below must stay empty, even if its edges are reversed.
  Rect next = {min_i(left, right), min_i(top, bottom),
               max_i(left, right), max_i(top, bottom)};
  if (!map_bounds(dc, &next, 0))
    return 0;
  RECORD_STATE(dc, 30, left, top, right, bottom);
  if (dc->clipped)
    next = restrict_bounds(dc->app_clip, next);
  if (next.left >= next.right || next.top >= next.bottom)
    next = (Rect){0};
  dc->app_clip = next;
  dc->clipped = 1;
  Rect box;
  return GetClipBox(id, &box);
}
EXPORT int GetClipRgn(Handle id, Handle rgn) {
  Context *dc = context(id);
  Rect *out = region(rgn);
  if (!dc || !out) {
    SetLastError(6);
    return -1;
  }
  if (!dc->clipped)
    return 0;
  if (!SetRectRgn(rgn, dc->app_clip.left, dc->app_clip.top,
                  dc->app_clip.right, dc->app_clip.bottom))
    return -1;
  return 1;
}
// Borrow the disjoint pieces only until the next GDI or application call.
const void *wxe_region_parts(Handle id, unsigned *count) {
  Rect *bounds = region(id);
  if (!bounds)
    return NULL;
  Object *o = object(id);
  *count = o->parts ? o->part_count : (bounds->left < bounds->right && bounds->top < bounds->bottom);
  return o->parts ? o->parts : bounds;
}
typedef struct {
  uint32_t size, type, count, bytes;
  Rect bounds;
  Rect parts[];
} RegionData;
_Static_assert(sizeof(RegionData) == 32, "RGNDATAHEADER layout");
EXPORT unsigned GetRegionData(Handle id, unsigned bytes, RegionData *out) {
  unsigned n;
  const Rect *parts = wxe_region_parts(id, &n);
  if (!parts) return 0;
  unsigned size = sizeof(*out) + n * sizeof(Rect);
  if (!out) return size;
  if (bytes < size) {
    SetLastError(122);
    return 0;
  }
  *out = (RegionData){sizeof(*out), 1, n, n * sizeof(Rect), *region(id)};
  // Native damage rectangles may arrive in invalidation order.
  for (unsigned i = 0; i < n; ++i) {
    Rect r = parts[i];
    unsigned j = i;
    while (j && (out->parts[j-1].top > r.top ||
                 (out->parts[j-1].top == r.top && out->parts[j-1].left > r.left))) {
      out->parts[j] = out->parts[j-1];
      --j;
    }
    out->parts[j] = r;
  }
  return size;
}
static void *band_alloc(size_t bytes) { return HeapAlloc(GetProcessHeap(), 0, bytes); }
static void band_free(void *p) { HeapFree(GetProcessHeap(), 0, p); }
#include "region_bands.h"
EXPORT int CombineRgn(Handle dest, Handle first, Handle second, int mode) {
  if (mode < 1 || mode > 5) {
    SetLastError(87);
    return 0;
  }
  unsigned count[2] = {0}, n;
  const Rect *src[2] = {wxe_region_parts(first, count), NULL};
  if (mode != 5)
    src[1] = wxe_region_parts(second, count + 1);
  if (!region(dest) || !src[0] || (mode != 5 && !src[1]))
    return 0;
  Rect *out = combine_bands(src, count, mode, &n);
  if (!out) {
    SetLastError(8);
    return 0;
  }
  Object *o = object(dest);
  if (o->parts) HeapFree(GetProcessHeap(), 0, o->parts);
  o->bounds = band_bounds(out, n);
  o->parts = n > 1 ? out : NULL;
  o->part_count = n > 1 ? n : 0;
  if (n <= 1) band_free(out);
  return n > 1 ? 3 : n + 1;
}
EXPORT int GetRgnBox(Handle id, Rect *out) {
  Rect *r = region(id);
  if (!r || !out)
    return 0;
  *out = *r;
  return r->left == r->right ? 1 : object(id)->parts ? 3 : 2;
}
EXPORT int PtInRegion(Handle id, int x, int y) {
  Rect *r = region(id);
  if (!r) return 0;
  Object *o = object(id);
  for (unsigned i = 0; i < (o->parts ? o->part_count : 1); ++i) {
    if (o->parts) r = &o->parts[i];
    if (r->left <= x && x < r->right && r->top <= y && y < r->bottom)
      return 1;
  }
  return 0;
}
EXPORT int RectInRegion(Handle id, const Rect *test) {
  Rect *r = region(id);
  if (!r || !test) return 0;
  Object *o = object(id);
  for (unsigned i = 0; i < (o->parts ? o->part_count : 1); ++i) {
    if (o->parts) r = &o->parts[i];
    if (max_i(r->left, test->left) < min_i(r->right, test->right) &&
        max_i(r->top, test->top) < min_i(r->bottom, test->bottom))
      return 1;
  }
  return 0;
}
EXPORT int EqualRgn(Handle first, Handle second) {
  Rect *a = region(first), *b = region(second);
  if (!a || !b) return 0;
  Object *x = object(first), *y = object(second);
  if (x->part_count != y->part_count) return 0;
  for (unsigned i = 0; i < x->part_count; ++i) {
    Rect *u = &x->parts[i], *v = &y->parts[i];
    if (u->left != v->left || u->right != v->right || u->top != v->top || u->bottom != v->bottom)
      return 0;
  }
  return a->left == b->left && a->top == b->top &&
         a->right == b->right && a->bottom == b->bottom;
}
EXPORT int OffsetRgn(Handle id, int dx, int dy) {
  Rect *r = region(id);
  if (!r)
    return 0;
  if (r->left == r->right)
    return 1;
  if (!region_coord((int64_t)r->left + dx) || !region_coord((int64_t)r->right + dx) ||
      !region_coord((int64_t)r->top + dy) || !region_coord((int64_t)r->bottom + dy)) {
    SetLastError(87);
    return 0;
  }
  r->left += dx;
  r->right += dx;
  r->top += dy;
  r->bottom += dy;
  Object *o = object(id);
  for (unsigned i = 0; i < o->part_count; ++i) {
    o->parts[i].left += dx;
    o->parts[i].right += dx;
    o->parts[i].top += dy;
    o->parts[i].bottom += dy;
  }
  return o->parts ? 3 : 2;
}
IMPORT int WideCharToMultiByte(unsigned, unsigned, const uint16_t *, int,
                               char *, int, const char *, int *);

typedef struct {
  int type, width, height, stride;
  uint16_t planes, depth;
  void *bits;
} LogicalBitmap;
EXPORT Handle CreateBitmapIndirect(const LogicalBitmap *b) {
  if (!b || b->type || b->width < 0 || b->width > MAX_EDGE ||
      (b->bits && b->stride != ((b->width * b->depth + 15) / 16) * 2))
    return 0;
  return CreateBitmap(b->width, b->height, b->planes, b->depth, b->bits);
}
EXPORT int GetBitmapDimensionEx(Handle id, Point *size) {
  Object *o = object(id);
  if (!o || o->kind != BITMAP || !size) return 0;
  *size = o->dimensions;
  return 1;
}
EXPORT int SetBitmapDimensionEx(Handle id, int x, int y, Point *old) {
  Object *o = object(id);
  if (!o || o->kind != BITMAP) return 0;
  if (old) *old = o->dimensions;
  o->dimensions = (Point){x, y};
  return 1;
}
EXPORT int GetBitmapBits(Handle id, int count, void *out) {
  Object *o = object(id);
  if (!o || o->kind != BITMAP || !o->image.bits || count < 0) return 0;
  Image *im = &o->image;
  if (o->mirror.rows) { // rows of its own format, the first one is on top
    const DibMirror *m = &o->mirror;
    int row_bytes = ((m->width * m->depth + 15) / 16) * 2, all = row_bytes * m->height;
    if (!out) return all;
    if (count > all) count = all;
    for (int at = 0; at < count; at += row_bytes) {
      int y = at / row_bytes;
      __builtin_memcpy((uint8_t *)out + at, m->rows + (size_t)m->stride * (m->bottom_up ? m->height - 1 - y : y),
                       min_i(row_bytes, count - at));
    }
    return count;
  }
  int stride = o->monochrome ? ((im->w + 15) / 16) * 2 : im->w * 4;
  int length = stride * im->h;
  if (!out) return length;
  if (count > length) count = length;
  uint8_t *dst = out;
  for (int offset = 0; offset < count; offset += stride) {
    Color *pixels = row(im, offset / stride);
    int bytes = min_i(stride, count - offset);
    if (!o->monochrome) {
      __builtin_memcpy(dst + offset, pixels, bytes);
      continue;
    }
    // Monochrome device bitmaps pack leftmost pixels in the high bits
    // and pad each row to a WORD. Never copy past a partial final row.
    for (int i = 0; i < bytes; ++i) {
      unsigned value = 0;
      for (int bit = 0; bit < 8 && i * 8 + bit < im->w; ++bit)
        if (pixels[i * 8 + bit]) value |= 0x80 >> bit;
      dst[offset + i] = value;
    }
  }
  return count;
}
typedef struct {
  LogicalBitmap bitmap;
  Header info;
  unsigned masks[3];
  Handle section;
  unsigned offset;
} DibInfo;
typedef struct {
  int height, width, escapement, orientation, weight;
  uint8_t italic, underline, strikeout, charset, output, clip, quality, pitch;
  uint16_t face[32];
} LogicalFont;
_Static_assert(sizeof(LogicalFont) == 92 && sizeof(LogicalBitmap) == 32 &&
               sizeof(DibInfo) == 104, "Win64 GDI object ABI");

typedef struct {
  LogicalFont font;
  uint16_t full[64], style[32], script[32];
} FamilyInfo;
typedef struct {
  TextMetrics metrics;
  uint32_t flags, em, height, average, signature[6];
} FamilyMetrics;
_Static_assert(sizeof(FamilyInfo) == 348 && sizeof(FamilyMetrics) == 100, "Win64 font enumeration ABI");
typedef int (*FamilyVisitor)(const FamilyInfo *, const FamilyMetrics *, unsigned, intptr_t);

// A named query visits each supported script. An unnamed one lists each
// family once. Keep all callback data local for nested enumerations.
EXPORT int EnumFontFamiliesExW(Handle dc, const LogicalFont *query,
                              FamilyVisitor visit, intptr_t data, unsigned flags) {
  if (!query || !visit || flags || !context(dc)) return 0;
  static const struct { uint8_t charset; uint16_t script[32]; } scripts[] = {
    {0,L"Western"}, {238,L"Central European"}, {204,L"Cyrillic"}, {161,L"Greek"},
    {162,L"Turkish"}, {186,L"Baltic"}, {163,L"Vietnamese"}
  };
  int result = 0, fixed;
  const uint16_t *name;
  for (unsigned index = 0; (name = wxe_family_name(index, query->face, &fixed)); ++index) {
    FamilyInfo info = {.font = {.height = 16, .weight = 400, .pitch = fixed ? 0x31 : 0x22}, .style = L"Regular"};
    for (unsigned j = 0; j < 31 && name[j]; ++j) info.full[j] = info.font.face[j] = name[j];
    FamilyMetrics m = {
      .metrics = {.height = 16, .ascent = 13, .descent = 3, .average = 14, .maximum = 37,
                  .weight = 400, .aspect_x = 1, .aspect_y = 1, .first = ' ', .last = 0xfffd,
                  .fallback = '?', .space = ' ', .family = 0x27},
      .flags = 0x40, .em = 2048, .height = 2444, .average = 2143
    };
    if (fixed) {
      fixed_text_metrics(&m.metrics, info.font.height);
      m.em = 1000, m.height = 1320, m.average = 600;
    }
    wxe_gdi_signature(fixed, m.signature);
    for (unsigned i = 0; i < sizeof scripts / sizeof scripts[0]; ++i) {
      if (query->charset != 1 && query->charset != scripts[i].charset) continue;
      m.metrics.charset = info.font.charset = scripts[i].charset;
      __builtin_memcpy(info.script, scripts[i].script, sizeof info.script);
      result = visit(&info, &m, 4, data);
      if (!result) return 0;
      if (!query->face[0]) break;
    }
  }
  return result;
}

IMPORT int MultiByteToWideChar(unsigned, unsigned, const char *, int, uint16_t *, int);

EXPORT Handle CreateFontIndirectW(const LogicalFont *f) {
  if (!f) {
    SetLastError(87);
    return 0;
  }
  return CreateFontW(f->height, f->width, f->escapement, f->orientation,
                     f->weight, f->italic, f->underline, f->strikeout,
                     f->charset, f->output, f->clip, f->quality, f->pitch,
                     f->face);
}

EXPORT Handle CreateFontIndirectA(const void *source) {
  if (!source) {
    SetLastError(87);
    return 0;
  }
  LogicalFont font = {0};
  const char *name = (const char *)source + offsetof(LogicalFont, face);
  __builtin_memcpy(&font, source, offsetof(LogicalFont, face));
  int n = 0;
  while (n < 32 && name[n])
    ++n;
  if (n && !MultiByteToWideChar(0, 0, name, n, font.face, 32))
    return 0;
  return CreateFontIndirectW(&font);
}

static int get_object(Handle id, int size, void *out, int wide) {
  Object *o = object(id);
  if (!o) {
    SetLastError(6);
    return 0;
  }
  union {
    LogicalFont font;
    uint16_t entries;
    struct { unsigned style, color; Handle hatch; } brush;
    struct { unsigned style; int x, y; unsigned color; } pen;
    DibInfo dib;
  } result;
  __builtin_memset(&result, 0, sizeof(result));
  int bytes;
  switch (o->kind) {
  case PALETTE:
    bytes = sizeof(result.entries);
    result.entries = o->entry_count;
    break;
  case PEN:
    bytes = sizeof(result.pen);
    result.pen.style = o->style;
    result.pen.x = o->width;
    result.pen.color = swap_rb(o->color);
    break;
  case BRUSH:
    bytes = sizeof(result.brush);
    result.brush.style = o->pattern_source ? 3 : o->style == 5 ? 1 : 0;
    result.brush.hatch = o->pattern_source;
    result.brush.color = swap_rb(brush_color(o));
    break;
  case BITMAP: {
    LogicalBitmap *b = &result.dib.bitmap;
    int mono = o == &objects[DEFAULT_BITMAP];
    b->width = mono ? 1 : o->image.w;
    b->height = mono ? 1 : o->image.h;
    b->planes = 1;
    b->depth = mono || o->monochrome ? 1 : o->mirror.rows ? o->mirror.depth : 32;
    b->stride = b->depth == 1 && !o->mirror.rows ? ((b->width + 15) / 16) * 2 : wxe_dib_stride(b->width, b->depth);
    bytes = sizeof(*b);
    if (o->dib.size) {
      b->bits = o->mirror.rows ? (void *)o->mirror.rows : (void *)o->image.bits;
      if (out && size >= (int)sizeof(DibInfo)) {
        result.dib.info = o->dib;
        if (o->dib.compression == 3)
          __builtin_memcpy(result.dib.masks, dib_rgb_masks, sizeof dib_rgb_masks);
        result.dib.section = o->section;
        result.dib.offset = o->offset;
        bytes = sizeof(DibInfo);
      }
    }
    break;
  }
  case FONT: {
    LogicalFont *f = &result.font;
    bytes = wide ? sizeof(*f) : 60;
    if (!out)
      return bytes;
    const uint16_t *name = o->face;
    if (o < objects + STOCK) {
      name = o == &objects[DEFAULT_FONT] ? u"System" : u"Segoe UI";
      f->height = 16;
      f->weight = 400;
      f->width = 8;
    } else {
      f->height = o->requested_height;
      f->width = o->width;
      f->weight = o->weight;
      f->italic = o->italic;
      f->underline = o->underline;
      f->strikeout = o->strikeout;
      f->charset = o->charset;
      f->output = o->output;
      f->clip = o->clip;
      f->quality = o->quality;
      f->pitch = o->pitch;
    }
    if (wide) {
      for (int i = 0; name[i]; ++i)
        f->face[i] = name[i];
    } else {
      // Limit the encoded face to 31 bytes without splitting a character.
      int n = 0;
      while (name[n]) ++n;
      while (n && WideCharToMultiByte(0, 0, name, n, NULL, 0, NULL, NULL) > 31) {
        --n;
        if (n && name[n] >= 0xdc00 && name[n] <= 0xdfff)
          --n;
      }
      if (n && !WideCharToMultiByte(0, 0, name, n, (char *)f->face, 31, NULL, NULL))
        return 0;
    }
    break;
  }
  default:
    return 0;
  }
  if (out) {
    if (size < bytes) {
      SetLastError(122);
      return 0;
    }
    __builtin_memcpy(out, &result, bytes);
  }
  return bytes;
}
EXPORT int GetObjectW(Handle id, int size, void *out) { return get_object(id, size, out, 1); }
EXPORT int GetObjectA(Handle id, int size, void *out) { return get_object(id, size, out, 0); }
IMPORT int WxeDrawTextMask(Handle, const u16 *, int, void *);
int wxe_text_cached(uintptr_t surface, const u16 *, int, void *, int *hit);
int wxe_large_text(const u16 *, int, void *);
int wxe_text_host(uintptr_t surface, const u16 *s, int n, void *data) {
  return (surface && WxeDrawTextMask(surface, s, n, data)) || wxe_large_text(s, n, data);
}

int wxe_text_request(Handle surface, const u16 *s, int n, void *data) {
  GFX_COUNT(GS_GDI_MASK);
  unsigned args[6];
  __builtin_memcpy(args, data, sizeof args);
  if (args[1] > 256) return wxe_large_text(s, n, data);
  int hit = 0, ok = wxe_text_cached(surface, s, n, data, &hit);
  if (hit) GFX_COUNT(GS_MASK_HIT);
  return ok;
}
#ifndef WXE_HOST_TEST
#define request_text wxe_text_request
#include "gdi_text.h"
#undef request_text
#endif
#ifndef WXE_HOST_TEST
#include "gdi_record_text.h"
#endif
#ifndef WXE_HOST_TEST
#include "text_fallback.h"
#endif
#ifndef WXE_HOST_TEST
EXPORT int DrawTextW(Handle, const uint16_t *, int, Rect *, unsigned);
#include "gdi_ellipsis.h"
#endif
EXPORT int DrawTextW(Handle id, const uint16_t *s, int n, Rect *r,
                     unsigned flags) {
    GFX_COUNT(GS_GDI_TEXT);
#ifndef WXE_HOST_TEST
  int shortened;
  if (flags & DT_ELLIPSIS && ellipsis_draw(id, s, n, r, flags, &shortened)) return shortened;
  // A thread without a window has no text host. It uses the outlines, and
  // the built-in table for what they lack.
  Handle surface = WxeGetSurface(0);
  if (surface == UINT32_MAX) surface = 0;
  Context *d = context(id);
  if (!(flags & 0x400)) RECORD(d, record_lines(d, s, n, r, flags));
  TextMetrics m;
  if (d && GetTextMetricsW(id, &m)) {
    const int empty = draw_nothing(s, n, r, flags, m.height);
    if (empty) return empty;
    // Drawing happens in device pixels. Measured sizes stay logical.
    int size = m.height - m.internal;
    const unsigned face = fixed_object(d->selected[FONT]) ? TEXT_FIXED : 0;
    if (!(flags & 0x400) &&
        !map_length(&size, d->graphics == 2 ? d->world.yy : 1, d->window_ext.y, d->viewport_ext.y))
      return 0;
    size = max_i(1, size < 0 ? -size : size);
    int width = 0, height = 0, pitch = 0;
    Color *bits = (flags & 0x400) ? NULL : wxe_dc_pixels(id, &width, &height, &pitch);
    Rect mapped, *area = r;
    if (r && !(flags & 0x400)) {
      mapped = *r;
      if (!map_bounds(d, &mapped, 0))
        return 0;
      area = &mapped;
    }
    int result = draw_wide(surface, s, n, area, flags | face, size, bits, width, height, pitch,
                           d->text, d->background, d->bk_mode == 2,
                           dc_bounds(d, (Rect){0, 0, width, height}));
    if (bits && result)
      changed(d);
    if (result || surface) return result;
  }
  if (d && flags & 0x400) return estimate_text(s, n, r, flags, m.average, m.height);
  if (d && s && r && n >= -1 && n <= 65535) {
    int width = 0, height = 0, pitch = 0;
    Color *bits = wxe_dc_pixels(id, &width, &height, &pitch);
    Rect mapped = *r;
    // A memory DC without a bitmap of its own shows nothing, the text still has its height.
    if (!bits) return estimate_text(s, n, &mapped, flags, m.average, m.height);
    if (!map_bounds(d, &mapped, 0)) return 0;
    int result = draw_plain(s, n, &mapped, flags, m.average, m.height, bits, pitch, d->text, d->background,
                            d->bk_mode == 2, dc_bounds(d, (Rect){0, 0, width, height}));
    if (result) changed(d);
    return result;
  }
#endif
  return r ? textout(id, 0, 0, s, 1, n, r, flags) : 0;
}
#define DRAW_EX EXPORT int
#include "gdi_draw_ex.h"
// Decode the process ACP before measuring or drawing, so all three ANSI
// entry points use the same font and advances as their wide counterparts.
static uint16_t *ansi_run(const char *s, int *n, uint16_t local[128]) {
  if (!s || *n < 0 || *n > 65535) return NULL;
  uint16_t *text = *n <= 128 ? local : malloc((size_t)*n * sizeof *text);
  if (!text) return NULL;
  if (!*n) { text[0] = 0; return text; }
  *n = MultiByteToWideChar(0, 0, s, *n, text, *n);
  if (*n) return text;
  if (text != local) free(text);
  return NULL;
}
EXPORT int DrawTextA(Handle id, const char *s, int n, Rect *r, unsigned flags) {
  if (n == -1 && s) {
    for (n = 0; n <= 4096 && s[n]; ++n) {}
  }
  if (!r || n > 4096) return 0;
  uint16_t local[128], *text = ansi_run(s, &n, local);
  if (!text) return 0;
  // The copy has no room for the dots of DT_MODIFYSTRING.
  int result = DrawTextW(id, text, n, r, flags & ~0x10000u);
  if (text != local) free(text);
  return result;
}
// Apply the reference-point convention in logical coordinates before
// mapping the glyphs. DrawText has its own independent formatting flags.
static int aligned_text(Handle id, int x, int y, const void *s, int n, int wide) {
  Context *d = context(id);
  if (!d || !s || n < 0 || n > 65535) return 0;
  unsigned align = d->text_align;
  if (align & 1) { x = d->pos.x; y = d->pos.y; }
  if (!limited(x) || !limited(y)) return 0;
  int width = n * 8, height = 16, ascent = 13;
#ifndef WXE_HOST_TEST
  int mask = wide && n > 0 && n <= 4096;
  if (mask) {
    Rect size = {0};
    TextMetrics metrics;
    if (!DrawTextW(id, s, n, &size, 0xc20) || !GetTextMetricsW(id, &metrics)) return 0;
    width = min_i(size.right, 8192);
    height = size.bottom;
    ascent = metrics.ascent;
  }
#endif
  if ((align & 6) == 6) x -= width / 2;
  else if (align & 2) x -= width;
  if ((align & 24) == 24) y -= ascent;
  else if (align & 8) y -= height;
  int result;
#ifndef WXE_HOST_TEST
  if (mask) {
    Rect line = {x, y, x + width, y + height};
    result = DrawTextW(id, s, n, &line, 0x820) != 0;
  } else
#endif
    result = textout(id, x, y, s, wide, n, NULL, 0);
  if (result && (align & 1) && (align & 6) != 6)
    d->pos.x = (align & 2) ? x : x + width;
  return result;
}
EXPORT int TextOutW(Handle id, int x, int y, const uint16_t *s, int n) {
#ifndef WXE_HOST_TEST
  Context *d = context(id);
  if (n >= 0) RECORD(d, record_text(d, x, y, 0, NULL, s, (unsigned)n, NULL));
#endif
  return aligned_text(id, x, y, s, n, 1);
}
EXPORT int TextOutA(Handle id, int x, int y, const char *s, int n) {
  uint16_t local[128], *text = ansi_run(s, &n, local);
  if (!text) return 0;
  int result = TextOutW(id, x, y, text, n);
  if (text != local) free(text);
  return result;
}
#ifndef WXE_HOST_TEST
#include "gdi_ext_text.h"
#endif
EXPORT int GetTextExtentPoint32W(Handle id, const void *s, int len, Point *p) {
  if (!context(id) || !p || len < 0 || len > 65535 || !s)
    return 0;
#ifndef WXE_HOST_TEST
  if (len > 0 && len <= 4096) {
    Rect line = {0};
    if (!DrawTextW(id, s, len, &line, 0xc20))
      return 0;
    *p = (Point){line.right, line.bottom};
    return 1;
  }
#endif
  *p = (Point){len * 8, 16};
  return 1;
}
EXPORT int GetTextExtentPoint32A(Handle id, const void *s, int len, Point *p) {
  uint16_t local[128], *text = ansi_run(s, &len, local);
  if (!text) return 0;
  int result = GetTextExtentPoint32W(id, text, len, p);
  if (text != local) free(text);
  return result;
}

// Use the same single-code-unit advances as TextOut and the corresponding
// GetTextExtentPoint32 path. Missing control glyphs use the default glyph.
EXPORT int GetCharWidth32W(Handle id, unsigned first, unsigned last, int *out) {
  if (!out || first > last || last > 0xffff || !context(id)) return 0;
  int fallback = -1;
  for (unsigned c = first; c <= last; ++c) {
    uint16_t ch = (uint16_t)c;
    Point size;
    if (c < 32 || (c >= 0xd800 && c <= 0xdfff)) {
      if (fallback < 0) {
        ch = '?';
        if (!GetTextExtentPoint32W(id, &ch, 1, &size)) return 0;
        fallback = size.x;
      }
      out[c - first] = fallback;
    } else {
      if (!GetTextExtentPoint32W(id, &ch, 1, &size)) return 0;
      out[c - first] = size.x;
    }
  }
  return 1;
}
EXPORT int GetCharWidth32A(Handle id, unsigned first, unsigned last, int *out) {
  if (!out || first > last || last > 255 || !context(id)) return 0;
  for (unsigned c = first; c <= last; ++c) {
    char ch = (char)c;
    Point size;
    if (!GetTextExtentPoint32A(id, &ch, 1, &size)) return 0;
    out[c - first] = size.x;
  }
  return 1;
}

unsigned wxe_gdi_count(void) {
  unsigned n = 0;
  // Stock objects and native display surfaces are shared, not allocated
  // GDI handles. Count the independently acquired device contexts.
  for (unsigned i = STOCK; i < OBJECTS; ++i)
    n += __atomic_load_n(&objects[i].kind, __ATOMIC_RELAXED) != 0;
  for (unsigned i = 0; i < DCS; ++i)
    n += __atomic_load_n(&context_used[i], __ATOMIC_ACQUIRE) != 0;
  return n;
}
#include "gdi_dib_brush.h"
#include "gdi_extra.h"

// No device context has a color profile. Colors are sRGB.
EXPORT int GetICMProfileW(uintptr_t dc, unsigned *units, uint16_t *name) {
    (void)dc, (void)name;
    SetLastError(units ? 2 : 87); // ERROR_FILE_NOT_FOUND
    return 0;
}
