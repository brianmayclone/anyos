// SPDX-License-Identifier: MIT
// BeginPaint and EndPaint of 64-bit programs, included by gdi.c. Between them
// a program changes only the area that was invalid.
#pragma once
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
  if (id && context(id)) context(id)->painting = 0;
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
  // The rest of the window keeps its content, whatever the program draws.
  Context *dc = context(id);
  if (dc && ps->rect.left < ps->rect.right && ps->rect.top < ps->rect.bottom)
    dc->paint_area = ps->rect, dc->painting = 1;
  return ps->dc = id;
}
EXPORT int EndPaint(Handle window, const Paint *ps) {
  Context *dc = ps && ps->dc ? context(ps->dc) : NULL;
  if (dc) dc->painting = 0;
  return ps && window && ps->dc && find_surface(ps->dc) && WxeGetSurface(window) == ps->dc &&
         wxe_dc_present(ps->dc);
}
