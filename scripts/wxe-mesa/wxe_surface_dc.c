// SPDX-License-Identifier: MIT
// IDirect3DSurface9::GetDC: programs write text on a surface with GDI.
#include "wxe_surface_dc.h"
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

// gdi32 can draw directly into 32 bit pixels. The layouts are public (d3dkmthk.h).
struct create_dc {
   void *pixels;
   D3DFORMAT format;
   UINT w, h, pitch;
   HDC device;
   PALETTEENTRY *colors;
   HDC dc;
   HANDLE bitmap;
};
struct destroy_dc {
   HDC dc;
   HANDLE bitmap;
};
typedef LONG(WINAPI *create_fn)(struct create_dc *);
typedef LONG(WINAPI *destroy_fn)(const struct destroy_dc *);
static FARPROC gdi(const char *name)
{
   HMODULE module = GetModuleHandleW(L"gdi32.dll");
   return module ? GetProcAddress(module, name) : NULL;
}

struct wxe_surface_dc {
   HDC dc;
   HBITMAP bitmap;
   HGDIOBJ previous;
   bool direct;
   uint32_t *copy, *before; // 32 bits per pixel, rows without gaps
   uint8_t *pixels;
   int pitch;
   unsigned w, h;
   D3DFORMAT format;
};

static unsigned pixel_size(D3DFORMAT format)
{
   switch (format) {
   case D3DFMT_X8R8G8B8:
   case D3DFMT_A8R8G8B8: return 4;
   case D3DFMT_R8G8B8: return 3;
   case D3DFMT_R5G6B5:
   case D3DFMT_X1R5G5B5:
   case D3DFMT_A1R5G5B5: return 2;
   default: return 0;
   }
}
bool wxe_surface_dc_format(D3DFORMAT format) { return pixel_size(format) != 0; }

static uint32_t load(const uint8_t *p, D3DFORMAT format)
{
   unsigned v = p[0] | p[1] << 8, r, g, b;
   if (format == D3DFMT_R5G6B5) {
      r = v >> 11, g = v >> 5 & 63, b = v & 31;
      return (r << 3 | r >> 2) << 16 | (g << 2 | g >> 4) << 8 | (b << 3 | b >> 2);
   }
   if (pixel_size(format) == 2) {
      r = v >> 10 & 31, g = v >> 5 & 31, b = v & 31;
      return (v >> 15) * 0xff000000u | (r << 3 | r >> 2) << 16 | (g << 3 | g >> 2) << 8 | (b << 3 | b >> 2);
   }
   v |= (unsigned)p[2] << 16;
   return pixel_size(format) == 4 ? v | (uint32_t)p[3] << 24 : v;
}
static void store(uint8_t *p, D3DFORMAT format, uint32_t c)
{
   unsigned r = c >> 16 & 255, g = c >> 8 & 255, b = c & 255;
   if (pixel_size(format) == 2) {
      unsigned v = format == D3DFMT_R5G6B5 ? (r >> 3) << 11 | (g >> 2) << 5 | b >> 3
                                           : (r >> 3) << 10 | (g >> 3) << 5 | b >> 3;
      p[0] = v, p[1] = v >> 8;
      return;
   }
   p[0] = b, p[1] = g, p[2] = r;
   if (pixel_size(format) == 4)
      p[3] = 0; // GDI has no alpha and clears it
}

void wxe_surface_dc_close(struct wxe_surface_dc *s, bool keep)
{
   if (s->direct) {
      const struct destroy_dc done = {s->dc, s->bitmap};
      destroy_fn destroy = (destroy_fn)(void *)gdi("D3DKMTDestroyDCFromMemory");
      GdiFlush();
      if (destroy)
         destroy(&done);
      free(s);
      return;
   }
   if (keep) {
      GdiFlush();
      // Only touched pixels: the others keep their alpha.
      unsigned size = pixel_size(s->format);
      for (unsigned y = 0; y < s->h; ++y) {
         const uint32_t *now = s->copy + (size_t)y * s->w, *old = s->before + (size_t)y * s->w;
         uint8_t *row = s->pixels + (ptrdiff_t)y * s->pitch;
         if (!memcmp(now, old, s->w * 4))
            continue;
         for (unsigned x = 0; x < s->w; ++x)
            if (now[x] != old[x])
               store(row + x * size, s->format, now[x]);
      }
   }
   if (s->dc) {
      if (s->previous)
         SelectObject(s->dc, s->previous);
      DeleteDC(s->dc);
   }
   if (s->bitmap)
      DeleteObject(s->bitmap);
   free(s->before);
   free(s);
}

struct wxe_surface_dc *wxe_surface_dc_open(const D3DLOCKED_RECT *pixels, const D3DSURFACE_DESC *desc)
{
   struct wxe_surface_dc *s = calloc(1, sizeof *s);
   if (!s)
      return NULL;
   s->pixels = pixels->pBits;
   s->pitch = pixels->Pitch;
   s->w = desc->Width;
   s->h = desc->Height;
   s->format = desc->Format;
   create_fn create = (create_fn)(void *)gdi("D3DKMTCreateDCFromMemory");
   struct create_dc direct = {s->pixels, s->format, s->w, s->h, s->pitch};
   if (create && s->pitch > 0 && !create(&direct)) {
      s->direct = true;
      s->dc = direct.dc;
      s->bitmap = direct.bitmap;
      return s;
   }
   BITMAPINFO info = {.bmiHeader = {.biSize = sizeof info.bmiHeader, .biWidth = s->w, .biHeight = -(LONG)s->h,
                                    .biPlanes = 1, .biBitCount = 32}};
   s->before = malloc((size_t)s->w * s->h * 4);
   s->dc = CreateCompatibleDC(NULL);
   s->bitmap = CreateDIBSection(s->dc, &info, DIB_RGB_COLORS, (void **)&s->copy, NULL, 0);
   s->previous = s->dc && s->bitmap ? SelectObject(s->dc, s->bitmap) : NULL;
   if (!s->before || !s->previous || !s->copy) {
      wxe_surface_dc_close(s, false);
      return NULL;
   }
   unsigned size = pixel_size(s->format);
   for (unsigned y = 0; y < s->h; ++y) {
      const uint8_t *row = s->pixels + (ptrdiff_t)y * s->pitch;
      for (unsigned x = 0; x < s->w; ++x)
         s->before[(size_t)y * s->w + x] = load(row + x * size, s->format);
   }
   memcpy(s->copy, s->before, (size_t)s->w * s->h * 4);
   return s;
}
HDC wxe_surface_dc_handle(const struct wxe_surface_dc *s) { return s->dc; }
