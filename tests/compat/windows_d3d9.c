// SPDX-License-Identifier: MIT
// PE64 WGL-backed Direct3D9 probe. Read actual framebuffer pixels before swap.
#include <stddef.h>
#include <stdint.h>
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport)
API H GetModuleHandleA(const char *);
API H LoadLibraryA(const char *);
API void *GetProcAddress(H, const char *);
API unsigned short RegisterClassExW(const void *);
API H DefWindowProcW(H, U, H, H);
API H CreateWindowExW(U, H, const unsigned short *, U, int, int, int, int, H, H,
                      H, H);
API int ShowWindow(H, int);
API int DestroyWindow(H);
API H MonitorFromWindow(H, U);
API __declspec(noreturn) void ExitProcess(U);
API void Sleep(U);
int _fltused;
static U size, moves, sizes;
static H proc(H h, U m, H w, H l) {
  if (m == 5) {
    size = l;
    ++sizes;
  }
  if (m == 3)
    ++moves;
  return m == 0x81 ? 1 : DefWindowProcW(h, m, w, l);
}
typedef struct Object Object;
struct Object {
  U (**vt)(Object *, ...);
};
#define CALL(obj, slot, ...) ((obj)->vt[slot]((obj), ##__VA_ARGS__))
void mainCRTStartup(void) {
  H module = GetModuleHandleA(NULL);
  H wc[10] = {80 | ((H)0x20 << 32), (H)proc, 0, module, 0, 0, 0, 0,
              (H)L"D3DTest",        0};
  H atom = RegisterClassExW(wc);
  H hwnd = CreateWindowExW(0, atom, L"Direct3D 9", 0x80000000, 150, 130, 320,
                           240, 0, 0, module, 0);
  sizes = moves = 0;
  if (ShowWindow(hwnd, 5) || size != (320 | (240 << 16)) || sizes != 1 ||
      moves != 1 || !ShowWindow(hwnd, 5) || sizes != 1 || moves != 1)
    ExitProcess(11);
  H library = LoadLibraryA("d3d9.dll");
  Object *(*factory)(U) = GetProcAddress(library, "Direct3DCreate9");
  if (!hwnd || !factory || factory(0))
    ExitProcess(1);
  Object *f = factory(32), *d, *vb, *ib, *tex, *back, *dst;
  U pp[16] = {320, 240, 22, 1, 0, 0, 1, 0, 0, 0, 1, 1, 77};
  if (!f || CALL(f, 9, 0, 1, 22, 22, 1) || CALL(f, 12, 0, 1, 22, 22, 77) ||
      CALL(f, 16, 0, 1, hwnd, 64, pp, &d))
    ExitProcess(2);
  // What WPF asks before it creates a device
  struct { U width, height, hz, format; } mode = {0};
  H (*monitor)(Object *, U) = (void *)f->vt[15];
  U info[76];
  if (monitor(f, 0) != MonitorFromWindow(hwnd, 2) || monitor(f, 1) ||
      CALL(f, 8, 0, &mode) || !mode.width || !mode.height || mode.format != 22 ||
      CALL(f, 6, 0, 22) != 1 || CALL(f, 7, 0, 22, 0, &mode) || !CALL(f, 7, 0, 22, 1, &mode) ||
      CALL(f, 14, 0, 1, info) || info[0] != 1 || info[22] < 2048)
    ExitProcess(12);
  typedef struct {
    float x, y, z;
    U bgra;
    float u, v;
  } Vertex;
  Vertex *v;
  uint16_t *idx;
  struct {
    int pitch;
    U *data;
  } rect;
  if (CALL(d, 26, 3 * sizeof(Vertex), 8, 0x142, 0, &vb, NULL) ||
      CALL(d, 27, 6, 8, 101, 0, &ib, NULL) ||
      CALL(d, 23, 1, 1, 1, 0, 21, 1, &tex, NULL))
    ExitProcess(3);
  if (!CALL(vb, 11, 1, 3 * sizeof(Vertex), &v, 0) ||
      CALL(vb, 11, 0, 0, &v, 0) || CALL(ib, 11, 0, 0, &idx, 0) ||
      CALL(tex, 19, 0, &rect, NULL, 0) || rect.pitch != 4)
    ExitProcess(4);
  v[0] = (Vertex){-.8f, -.8f, .5f, 0xffffffff, 0, 0};
  v[1] = (Vertex){.8f, -.8f, .5f, 0xffffffff, 1, 0};
  v[2] = (Vertex){0, .8f, .5f, 0xffffffff, 0, 1};
  idx[0] = 0;
  idx[1] = 1;
  idx[2] = 2;
  rect.data[0] = 0xff00cc44;
  if (CALL(vb, 12) || CALL(ib, 12) || CALL(tex, 20, 0) || CALL(d, 65, 0, tex) ||
      CALL(d, 89, 0x142) || CALL(d, 100, 0, vb, 0, sizeof(Vertex)) ||
      CALL(d, 104, ib))
    ExitProcess(5);
  U (*clear)(Object *, U, void *, U, U, float, U) = (void *)d->vt[43];
  if (CALL(d, 57, 22, 1) || clear(d, 0, NULL, 3, 0xff2200aa, 1.f, 0) ||
      CALL(d, 41) || !CALL(d, 82, 4, 0, 0, 2, 0, 1) ||
      CALL(d, 82, 4, 0, 0, 3, 0, 1) || CALL(d, 42))
    ExitProcess(6);
  if (CALL(d, 18, 0, 0, 0, &back) || CALL(d, 36, 320, 240, 22, 2, &dst, NULL) ||
      CALL(d, 32, back, dst) || CALL(dst, 13, &rect, NULL, 16) ||
      rect.pitch != 1280)
    ExitProcess(7);
  if ((rect.data[120 * 320 + 160] & 0xffffff) != 0x00cc44 ||
      (rect.data[5] & 0xffffff) != 0x2200aa)
    ExitProcess(8);
  if (CALL(dst, 14) || CALL(d, 17, NULL, NULL, NULL, NULL))
    ExitProcess(9);
  Sleep(1200);
  if (CALL(dst, 2) || CALL(back, 2) || CALL(vb, 2) || CALL(tex, 2) ||
      CALL(ib, 2) || CALL(d, 2) || CALL(f, 2) || !DestroyWindow(hwnd))
    ExitProcess(10);
  ExitProcess(0);
}
