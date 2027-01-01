// SPDX-License-Identifier: MIT
// GDI pixel-format calls are serviced by the OpenGL driver loaded by the
// application. Never load a provider implicitly from the working directory.
#ifndef _M_IX86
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

#endif

#ifndef WXE_HOST_TEST
#ifdef _M_IX86
#define WGL_API(name, size) WIN(name, size)
#define WGL_CALL __stdcall
u32 __stdcall GetCurrentThreadId(void);
u32 __stdcall GetModuleHandleW(const u16 *);
void *__stdcall GetProcAddress(u32, const char *);
#else
#define WGL_API(name, size) EXPORT
#define WGL_CALL
IMPORT Handle GetModuleHandleW(const uint16_t *);
IMPORT void *GetProcAddress(Handle, const char *);
#endif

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

static void *wgl_entry(const char *name) {
  uintptr_t driver = GetModuleHandleW((const uint16_t *)L"opengl32.dll");
  return driver ? GetProcAddress(driver, name) : NULL;
}

#define WGL_DISPATCH(name, size, signature, args)                            \
  int WGL_API(name, size) name signature {                                   \
    unsigned *active = enter_wgl();                                          \
    if (!active) return 0;                                                   \
    int (WGL_CALL *call) signature = wgl_entry("wgl" #name);                 \
    int result = call ? call args : 0;                                       \
    __atomic_store_n(active, 0, __ATOMIC_RELEASE);                            \
    return result;                                                           \
  }
WGL_DISPATCH(ChoosePixelFormat, 8, (uintptr_t dc, const void *desc), (dc, desc))
WGL_DISPATCH(DescribePixelFormat, 16, (uintptr_t dc, int index, unsigned size, void *desc),
             (dc, index, size, desc))
WGL_DISPATCH(SetPixelFormat, 12, (uintptr_t dc, int index, const void *desc), (dc, index, desc))
WGL_DISPATCH(GetPixelFormat, 4, (uintptr_t dc), (dc))

int WGL_API(SwapBuffers, 4) SwapBuffers(uintptr_t dc) {
  // A WGL application may retain its HDC and never enter BeginPaint.
  // Match the backing stride before the driver calls StretchDIBits.
#ifdef _M_IX86
  Context *d = context(dc);
  if (!d || d->bitmap || d->local_pixels || !d->surface || d->surface == UINT32_MAX)
    return 0;
  // PE32 lazily resizes its per-thread canvas on the next pixel access.
  // Keep only the surface ID across the provider callback.
  u32 surface = d->surface;
  check_canvas(surface);
#else
  Rect bounds;
  if (!context(dc) || !GetClientRect(dc, &bounds) || !resize_display_dc(dc, bounds, 0))
    return 0;
#endif
  unsigned *active = enter_wgl();
  if (!active) return 0;
  int (WGL_CALL *swap)(uintptr_t) = wgl_entry("wglSwapBuffers");
  int ok = swap && swap(dc);
  __atomic_store_n(active, 0, __ATOMIC_RELEASE);
  // A direct PE32 frame has already discarded its canvas. Flush only
  // a pending software image, even when the caller retains its DC.
#ifdef _M_IX86
  return ok && flush_window(surface);
#else
  return ok && wxe_dc_present(dc);
#endif
}
#undef WGL_DISPATCH
#undef WGL_CALL
#undef WGL_API
#endif
