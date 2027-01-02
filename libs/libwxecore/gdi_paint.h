// SPDX-License-Identifier: MIT
// BeginPaint and EndPaint of 64-bit programs, included by gdi.c. Between them
// a program changes only the area that was invalid.
#pragma once
EXPORT int SaveDC(Handle);
EXPORT int RestoreDC(Handle, int);
EXPORT int IntersectClipRect(Handle, int, int, int, int);
uintptr_t SendMessageW(Handle, unsigned, uintptr_t, uintptr_t);
int wxe_take_erase(Handle);
static int update_region(Handle, Object *, Rect *);
// The invalid region belongs to the window, outside the SaveDC stack.
// Caller holds the surface lock while replacing or reading the parts.
static void clear_paint(Surface *slot) {
  slot->dc.painting = 0;
  if (slot->paint_parts) HeapFree(GetProcessHeap(), 0, slot->paint_parts);
  slot->paint_parts = NULL;
  slot->paint_count = 0;
}
EXPORT Handle BeginPaint(Handle window, Paint *ps) {
  if (!ps || !window)
    return 0;
  *ps = (Paint){0};
  Handle id = WxeGetSurface(window);
  if (!id || !context(id) || !GetClientRect(window, &ps->rect))
    return 0;
  if (!resize_display_dc(id, ps->rect, 0))
    return 0;
  // Take ownership before ValidateRect consumes the update. WM_ERASEBKGND
  // needs the same clipping as the subsequent WM_PAINT drawing.
  Object update = {0};
  if (!update_region(window, &update, &ps->rect)) return 0;
  Surface *slot = lock_surface(id);
  if (!slot) {
    if (update.parts) HeapFree(GetProcessHeap(), 0, update.parts);
    return 0;
  }
  clear_paint(slot);
  slot->paint_parts = update.parts;
  slot->paint_count = update.part_count;
  slot->dc.paint_area = ps->rect;
  slot->dc.painting = ps->rect.left < ps->rect.right && ps->rect.top < ps->rect.bottom;
  unlock_surface(slot);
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
  if (!ps || !ps->dc || !window || WxeGetSurface(window) != ps->dc) return 0;
  Surface *slot = lock_surface(ps->dc);
  if (!slot) return 0;
  clear_paint(slot);
  unlock_surface(slot);
  return wxe_dc_present(ps->dc);
}
