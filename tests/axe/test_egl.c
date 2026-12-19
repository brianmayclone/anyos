// Host test for the AXE EGL configuration chooser and RGB565 presentation.
// Run cc -std=c11 -O2 tests/axe/test_egl.c -o test_egl && ./test_egl
#include <assert.h>
#include "egl.c"

static uint32_t pixels[360 * 640];
int gl_init_software(unsigned w, unsigned h) { return w == 360 && h == 640; }
void gl_deinit(void) {}
const uint32_t *gl_swap_buffers(void) { return pixels; }

int main(void) {
  void *d = eglGetDisplay(NULL);
  assert(eglInitialize(d, NULL, NULL));
  void *list[4];
  int n;
  int rgb[] = {0x3024, 5, 0x3023, 6, 0x3022, 5, 0x3040, 4, 0x3038};
  assert(eglChooseConfig(d, rgb, NULL, 0, &n) && n == 3);
  assert(eglChooseConfig(d, rgb, list, 1, &n) && n == 1);
  assert(eglChooseConfig(d, rgb, list, 3, &n) && n == 3);
  int bits, alpha;
  assert(eglGetConfigAttrib(d, list[2], 0x3020, &bits) && bits == 16);
  assert(eglGetConfigAttrib(d, list[1], 0x3021, &alpha) && alpha == 0);
  int rgba[] = {0x3021, 8, 0x3038};
  assert(eglChooseConfig(d, rgba, NULL, 0, &n) && n == 1);
  int samples[] = {0x3031, 4, 0x3038};
  assert(eglChooseConfig(d, samples, NULL, 0, &n) && n == 0);
  int bad[] = {0x1234, 4, 0x3038};
  assert(!eglChooseConfig(d, bad, NULL, 0, &n) && eglGetError() == 0x3004);
  int version[] = {0x3098, 2, 0x3038};
  void *c = eglCreateContext(d, list[2], NULL, version);
  void *w = eglCreateWindowSurface(d, list[2], pixels, NULL);
  assert(c && w && eglMakeCurrent(d, w, w, c));
  pixels[0] = 0xff07fdff;
  assert(eglSwapBuffers(d, w));
  copy_egl(pixels);
  assert(pixels[0] == 0xffffff00);
  assert(eglMakeCurrent(d, NULL, NULL, NULL));
  assert(eglDestroySurface(d, w) && eglDestroyContext(d, c));
  assert(eglTerminate(d));
}
