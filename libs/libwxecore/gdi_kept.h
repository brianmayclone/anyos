// SPDX-License-Identifier: MIT
// Included by gdi.c: window DCs that a program keeps while the window grows.
// A picture that reaches beyond the stored pixels can mean a larger window.
static int beyond(const Context *d, const Image *im, int right, int bottom) {
  return d->window && (right > im->w || bottom > im->h);
}
// A program can also draw after a new size without BeginPaint. A window that
// has no pixels yet gets them with its first drawing.
static void fit_to_window(Handle id) {
  Context *d = context(id);
  Rect bounds;
  if (d && d->selected[BITMAP]->image.bits && GetClientRect(id, &bounds))
    resize_display_dc(id, bounds, 1);
}
// The same for a DC the program kept. A minimized window has no client area,
// but its pixels are needed again.
static int fit_kept_dc(Handle id) {
  Rect bounds;
  if (!GetClientRect(id, &bounds) || bounds.right <= 0 || bounds.bottom <= 0) return 0;
  fit_to_window(id);
  return 1;
}
// A window takes only pictures of its own size, and the program may have kept
// its DC since the window had another one. Not between wxe_begin_present and
// wxe_end_present: a new size needs the lock that those hold.
static int present_fitted(Handle id) {
  while (!wxe_dc_present(id)) {
    Surface *s = find_surface(id);
    if (!s) return 0;
    int width = s->bitmap.image.w, height = s->bitmap.image.h;
    if (!fit_kept_dc(id) || (s->bitmap.image.w == width && s->bitmap.image.h == height)) return 0;
    s->dc.dirty = 1;
  }
  return 1;
}
