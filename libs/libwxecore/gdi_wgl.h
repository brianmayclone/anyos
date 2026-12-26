// SPDX-License-Identifier: MIT
// GDI pixel-format calls are serviced by the OpenGL driver loaded by the
// application. Never load a provider implicitly from the working directory.
// GetDC(NULL) and GetWindowDC allocate independent common DCs. Verify
// the live handle and its owner before exposing the associated HWND.
EXPORT Handle WindowFromDC(Handle dc) {
  if (!dc) return 0;
  unsigned i = dc % DCS;
  if (contexts[i].id == dc) {
    if (!display_thread[i] || display_thread[i] != GetCurrentThreadId())
      return 0;
    Handle window = contexts[i].target;
    if (!WxeGetSurface(window) && !IsWindow(window)) return 0;
    return window ? window : 1; // USER32 GetDesktopWindow
  }
  // A root display DC is its HWND. A WGL worker may need the identity
  // of a DC owned by the UI thread after the owner released its context.
  // GetClientRect validates a live process-local root without borrowing
  // the owner's command slot. Keep private DCs and child IDs thread-local.
  if (!is_display_dc(dc)) {
    Rect bounds;
    return dc > 1 && dc < 0x10000000 && GetClientRect(dc, &bounds) ? dc : 0;
  }
  return dc == UINT32_MAX ? 1 : dc;
}

#ifndef WXE_HOST_TEST
IMPORT Handle GetModuleHandleW(const uint16_t *);
IMPORT void *GetProcAddress(Handle, const char *);

// A provider can call back into GDI to ask for a format before it has
// associated one with the window. Avoid recursively entering the provider.
static unsigned active_wgl[64];
static unsigned *enter_wgl(void) {
  unsigned tid = GetCurrentThreadId();
  for (unsigned i = 0; i < 64; ++i) {
    if (__atomic_load_n(&active_wgl[i], __ATOMIC_ACQUIRE) == tid)
      return NULL;
  }
  for (unsigned i = 0; i < 64; ++i) {
    unsigned empty = 0;
    if (__atomic_compare_exchange_n(&active_wgl[i], &empty, tid, 0,
                                    __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
      return &active_wgl[i];
  }
  return NULL;
}

#define WGL_DISPATCH(name, signature, args)                                  \
  EXPORT int name signature {                                                \
    unsigned *active = enter_wgl();                                          \
    if (!active) return 0;                                                   \
    Handle driver = GetModuleHandleW(L"opengl32.dll");                        \
    int (*call) signature = driver ? GetProcAddress(driver, "wgl" #name) : NULL; \
    int result = call ? call args : 0;                                       \
    __atomic_store_n(active, 0, __ATOMIC_RELEASE);                            \
    return result;                                                           \
  }
WGL_DISPATCH(ChoosePixelFormat, (Handle dc, const void *desc), (dc, desc))
WGL_DISPATCH(DescribePixelFormat, (Handle dc, int index, unsigned size, void *desc),
             (dc, index, size, desc))
WGL_DISPATCH(SetPixelFormat, (Handle dc, int index, const void *desc), (dc, index, desc))
WGL_DISPATCH(GetPixelFormat, (Handle dc), (dc))
EXPORT int SwapBuffers(Handle dc) {
  // A WGL application may retain its HDC and never enter BeginPaint.
  // Match the backing stride before the driver calls StretchDIBits.
  Rect bounds;
  if (!context(dc) || !GetClientRect(dc, &bounds) || !resize_display_dc(dc, bounds, 0))
    return 0;
  unsigned *active = enter_wgl();
  if (!active) return 0;
  Handle driver = GetModuleHandleW(L"opengl32.dll");
  int (*swap)(Handle) = driver ? GetProcAddress(driver, "wglSwapBuffers") : NULL;
  int ok = swap && swap(dc);
  __atomic_store_n(active, 0, __ATOMIC_RELEASE);
  // Software drivers can finish the frame via StretchDIBits. Present the
  // completed surface even if the caller retains its DC across frames.
  return ok && wxe_dc_present(dc);
}
#undef WGL_DISPATCH
#endif
