// SPDX-License-Identifier: MIT
// Native unit test for the freestanding raster code with an in-memory display.
#include <assert.h>
#include <stdlib.h>
#include <string.h>
#define WXE_HOST_TEST
#include "../../libs/libwxecore/gdi.c"

static unsigned frames;
Handle GetProcessHeap(void) { return 1; }
void *HeapAlloc(Handle heap, unsigned flags, size_t bytes) {
  assert(heap == 1 && flags == 8);
  return calloc(1, bytes);
}
int HeapFree(Handle heap, unsigned flags, void *p) {
  assert(heap == 1 && !flags);
  free(p);
  return 1;
}
Handle GetDC(Handle id) { return (!id || id == 42) ? 42 : 0; }
int WxeGetDisplayCaps(int index) { return index == 88 ? 144 : 0; }
int GetClientRect(Handle id, Rect *out) {
  assert(id == 42);
  *out = (Rect){0, 0, 6, 4};
  return 1;
}
int SetDIBitsToDevice(Handle id, int x, int y, unsigned w, unsigned h, int sx,
                      int sy, unsigned first, unsigned n, const void *bits,
                      const Header *info, unsigned usage) {
  assert(id == 42 && !x && !y && !sx && !sy && !first && !usage);
  assert(w == 6 && h == 4 && n == h && info->width == 6 && info->height == -4 &&
         info->depth == 32);
  assert(((const Color *)bits)[0] == 0xff0000);
  frames++;
  return h;
}

int main(void) {
  Paint ps;
  Handle window = BeginPaint(42, &ps);
  assert(window == 42 && ps.dc == 42 && ps.rect.bottom == 4);
  Handle a = CreateCompatibleDC(window), b = CreateCompatibleDC(0);
  assert(GetDeviceCaps(window, 88) == 144 && GetDeviceCaps(a, 88) == 144);
  assert(!GetDeviceCaps(0, 88) && !GetDeviceCaps(453, 88));
  assert(!CreateCompatibleBitmap(a, -1, 1) &&
         !CreateCompatibleBitmap(b, 1, 8193));
  Handle small = CreateCompatibleBitmap(window, 3, 2);
  Handle a0 = SelectObject(a, small);
  assert(a0 && !DeleteObject(small) && !SelectObject(b, small));
  Handle red = CreateSolidBrush(255);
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
  Handle b0 = SelectObject(b, dib);
  info.depth = 24;
  assert(SetDIBits(b, dib, 0, 2, data, &info, 0) == 2);
  assert(((Color *)bits)[2] == 255 && GetPixel(b, 2, 1) == 0xff0000);
  assert(SetDIBits(b, dib, 1, 2, data, &info, 0) == 0);
  assert(StretchBlt(window, -1, 0, 6, 4, b, 0, 0, 3, 2, SRCCOPY));
  assert(GetPixel(window, 3, 2) == 0xff0000);
  assert(frames == 0 && EndPaint(42, &ps) && frames == 1);
  assert(GdiFlush() && frames == 1);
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
  release(&backing.image);
  assert(!pixels);
}
