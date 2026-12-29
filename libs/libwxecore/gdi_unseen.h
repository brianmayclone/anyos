// SPDX-License-Identifier: MIT
// Drawing to a window that shows nothing.
// A window can be valid without pixels: hidden, empty, or between the start of
// DestroyWindow and its return, which other threads see. Drawing then has no
// effect and still succeeds, as with an empty visible region. Without a window
// the DC is gone too.
static int draws_nothing(Handle id) {
  Context *d = context(id);
  if (d && !d->screen && !d->window)
    return 0;
  Rect r;
  if (d && is_display_dc(id) && GetClientRect(id, &r) && r.right && r.bottom) {
    SetLastError(8); // the window has an area, but there was no memory for it
    return 0;
  }
  if (IsWindow(d && d->screen ? d->target : id))
    return 1;
  SetLastError(6); // ERROR_INVALID_HANDLE
  return 0;
}
