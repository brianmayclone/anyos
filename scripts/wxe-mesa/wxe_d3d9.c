// SPDX-License-Identifier: MIT
// Direct3D 9 entry points for Gallium Nine on Windows windows. The frontend
// supplies the device. This file supplies the adapter list, display modes
// and the presentation interface that Nine expects from its host.
#include "adapter9.h"
#include "device9.h"
#include "nine_pipe.h"
#include "wxe_present.h"

#include "frontend/sw_winsys.h"
#include "gdi/gdi_sw_winsys.h"
#include "pipe/p_context.h"
#include "pipe/p_screen.h"
#include "util/u_inlines.h"
#include "util/u_memory.h"
#include "virgl/virgl_public.h"
#include "virgl/vtest/virgl_vtest_public.h"

#include <stdio.h>

void d3d_match_vendor_id(D3DADAPTER_IDENTIFIER9 *, unsigned, unsigned, const char *);
void d3d_fill_driver_version(D3DADAPTER_IDENTIFIER9 *);
void d3d_fill_cardname(D3DADAPTER_IDENTIFIER9 *);

static const GUID iid_unknown = {0x00000000, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID iid_d3d9 = {0x81bdcbca, 0x64d4, 0x426d, {0xae, 0x8d, 0xad, 0x01, 0x47, 0xf4, 0x27, 0x5c}};
static const GUID iid_d3d9ex = {0x02177241, 0x69fc, 0x400c, {0x8f, 0xf1, 0x93, 0xa4, 0x4d, 0xf6, 0x86, 0x1d}};
static bool same(REFIID a, const GUID *b) { return !memcmp(a, b, sizeof *b); }

// ---------------------------------------------------------------- window

// Where one frame goes. The output thread opens its own device context.
struct target {
   HWND window;
   LONG x, y;
};
static HDC target_open(void *drawable)
{
   struct target *t = drawable;
   HDC dc = GetDC(t->window); // NULL once the window is gone
   if (dc && (t->x || t->y))
      SetViewportOrgEx(dc, t->x, t->y, NULL);
   return dc;
}
static void target_close(void *drawable, HDC dc)
{
   if (dc)
      ReleaseDC(((struct target *)drawable)->window, dc);
}
// wxe_pipe.h
void wxe_output_wait(void);
extern struct wxe_pipe_figures {
   int64_t full, reply;
   uint64_t sent, received;
} wxe_pipe_figures;

struct present {
   ID3DPresentVtbl *vtbl;
   LONG refs;
   HWND focus, window;
   bool full;
   unsigned w, h; // of the exclusive mode
   LONG style, exstyle;
   RECT place;
   HCURSOR cursor;
   unsigned interval;
   LARGE_INTEGER due;
   struct target target[2]; // the frame under way and the next one
   unsigned turn;
   // Optional statistics
   DWORD since;
   unsigned frames;
   LONGLONG shown, held; // ticks spent in the output and waiting for the refresh
};
static struct present *from(ID3DPresent *p) { return (struct present *)p; }

static void windowed(struct present *p)
{
   if (!p->full)
      return;
   p->full = false;
   ChangeDisplaySettingsExW(NULL, NULL, NULL, 0, NULL);
   if (!IsWindow(p->window))
      return;
   SetWindowLongW(p->window, GWL_STYLE, p->style);
   SetWindowLongW(p->window, GWL_EXSTYLE, p->exstyle);
   SetWindowPos(p->window, HWND_NOTOPMOST, p->place.left, p->place.top,
                p->place.right - p->place.left, p->place.bottom - p->place.top,
                SWP_FRAMECHANGED | SWP_NOACTIVATE);
}

static HRESULT fullscreen(struct present *p, unsigned w, unsigned h, unsigned rate)
{
   DEVMODEW mode = {.dmSize = sizeof mode, .dmBitsPerPel = 32, .dmPelsWidth = w, .dmPelsHeight = h,
                    .dmFields = DM_BITSPERPEL | DM_PELSWIDTH | DM_PELSHEIGHT};
   if (rate) {
      mode.dmDisplayFrequency = rate;
      mode.dmFields |= DM_DISPLAYFREQUENCY;
   }
   LONG rc = ChangeDisplaySettingsExW(NULL, &mode, NULL, CDS_FULLSCREEN, NULL);
   if (rc != DISP_CHANGE_SUCCESSFUL && rate) {
      mode.dmFields &= ~DM_DISPLAYFREQUENCY;
      rc = ChangeDisplaySettingsExW(NULL, &mode, NULL, CDS_FULLSCREEN, NULL);
   }
   if (rc != DISP_CHANGE_SUCCESSFUL)
      return D3DERR_NOTAVAILABLE;
   if (!p->full) {
      GetWindowRect(p->window, &p->place);
      p->style = GetWindowLongW(p->window, GWL_STYLE);
      p->exstyle = GetWindowLongW(p->window, GWL_EXSTYLE);
      p->full = true;
      SetWindowLongW(p->window, GWL_STYLE, (p->style & ~WS_OVERLAPPEDWINDOW) | WS_POPUP | WS_VISIBLE);
      SetWindowLongW(p->window, GWL_EXSTYLE, p->exstyle & ~(WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE));
   }
   p->w = w;
   p->h = h;
   SetWindowPos(p->window, HWND_TOPMOST, 0, 0, w, h, SWP_FRAMECHANGED | SWP_SHOWWINDOW);
   SetForegroundWindow(p->window); // exclusive output needs the input focus
   return D3D_OK;
}

// Exclusive output covers the monitor even after the program resized the
// device window, so put the window back before the next frame.
static void cover(struct present *p)
{
   RECT r;
   if (p->full && !IsIconic(p->window) && GetClientRect(p->window, &r) &&
       (r.right != (LONG)p->w || r.bottom != (LONG)p->h))
      SetWindowPos(p->window, HWND_TOPMOST, 0, 0, p->w, p->h, SWP_NOACTIVATE);
}

static HRESULT WINAPI present_query(ID3DPresent *p, REFIID iid, void **out)
{
   if (!out)
      return E_POINTER;
   *out = NULL;
   if (!same(iid, &iid_unknown))
      return E_NOINTERFACE;
   *out = p;
   ID3DPresent_AddRef(p);
   return S_OK;
}
static ULONG WINAPI present_add(ID3DPresent *p) { return InterlockedIncrement(&from(p)->refs); }
static ULONG WINAPI present_release(ID3DPresent *base)
{
   struct present *p = from(base);
   ULONG refs = InterlockedDecrement(&p->refs);
   if (!refs) {
      wxe_output_wait();
      windowed(p);
      if (p->cursor)
         DestroyCursor(p->cursor);
      FREE(p);
   }
   return refs;
}
static HRESULT WINAPI present_params(ID3DPresent *base, D3DPRESENT_PARAMETERS *pp, D3DDISPLAYMODEEX *mode)
{
   struct present *p = from(base);
   HWND window = pp->hDeviceWindow ? pp->hDeviceWindow : p->focus;
   if (!IsWindow(window))
      return D3DERR_INVALIDCALL;
   if (window != p->window)
      windowed(p);
   p->window = window;
   if (pp->Windowed) {
      RECT r;
      windowed(p);
      GetClientRect(window, &r);
      if (!pp->BackBufferWidth)
         pp->BackBufferWidth = MAX2(r.right, 1);
      if (!pp->BackBufferHeight)
         pp->BackBufferHeight = MAX2(r.bottom, 1);
   } else {
      if (!pp->BackBufferWidth || !pp->BackBufferHeight)
         return D3DERR_INVALIDCALL;
      HRESULT hr = fullscreen(p, mode ? mode->Width : pp->BackBufferWidth,
                              mode ? mode->Height : pp->BackBufferHeight,
                              pp->FullScreen_RefreshRateInHz);
      if (FAILED(hr))
         return hr;
   }
   switch (pp->PresentationInterval) {
   case D3DPRESENT_INTERVAL_IMMEDIATE: p->interval = 0; break;
   case D3DPRESENT_INTERVAL_TWO: p->interval = 2; break;
   case D3DPRESENT_INTERVAL_THREE: p->interval = 3; break;
   case D3DPRESENT_INTERVAL_FOUR: p->interval = 4; break;
   default: p->interval = 1;
   }
   p->due.QuadPart = 0;
   return D3D_OK;
}
static HRESULT WINAPI present_no_dmabuf(ID3DPresent *p, int fd, int w, int h, int stride, int depth, int bpp, D3DWindowBuffer **out)
{
   *out = NULL;
   return D3DERR_DRIVERINTERNALERROR;
}
// A window buffer is the pipe resource itself, see wxe_window_buffer.
static HRESULT WINAPI present_destroy(ID3DPresent *p, D3DWindowBuffer *buffer)
{
   struct pipe_resource *res = (struct pipe_resource *)buffer;
   pipe_resource_reference(&res, NULL);
   return D3D_OK;
}
static HRESULT WINAPI present_released(ID3DPresent *p, D3DWindowBuffer *buffer) { return D3D_OK; }
static HRESULT WINAPI present_front(ID3DPresent *p, D3DWindowBuffer *buffer) { return D3DERR_DRIVERINTERNALERROR; }
static HRESULT WINAPI present_buffer(ID3DPresent *p, D3DWindowBuffer *buffer, HWND window, const RECT *src,
                                     const RECT *dst, const RGNDATA *dirty, DWORD flags)
{
   return D3DERR_DRIVERINTERNALERROR; // wxe_present has the pipe context
}
static HRESULT WINAPI present_raster(ID3DPresent *p, D3DRASTER_STATUS *out)
{
   LARGE_INTEGER now, hz;
   int lines = GetSystemMetrics(SM_CYSCREEN);
   QueryPerformanceCounter(&now);
   QueryPerformanceFrequency(&hz);
   // Presentation has no scanout position. Derive a steady 60 Hz sweep.
   unsigned total = lines + lines / 20 + 1;
   out->ScanLine = (now.QuadPart * 60 % hz.QuadPart) * total / hz.QuadPart;
   out->InVBlank = out->ScanLine >= (unsigned)lines;
   if (out->InVBlank)
      out->ScanLine = 0;
   return D3D_OK;
}
static void current_mode(D3DDISPLAYMODEEX *out)
{
   DEVMODEW mode = {.dmSize = sizeof mode};
   if (!EnumDisplaySettingsW(NULL, ENUM_CURRENT_SETTINGS, &mode)) {
      mode.dmPelsWidth = GetSystemMetrics(SM_CXSCREEN);
      mode.dmPelsHeight = GetSystemMetrics(SM_CYSCREEN);
      mode.dmDisplayFrequency = 60;
   }
   *out = (D3DDISPLAYMODEEX){sizeof *out, mode.dmPelsWidth, mode.dmPelsHeight, mode.dmDisplayFrequency,
                             D3DFMT_X8R8G8B8, D3DSCANLINEORDERING_PROGRESSIVE};
}
static HRESULT WINAPI present_mode(ID3DPresent *p, D3DDISPLAYMODEEX *mode, D3DDISPLAYROTATION *rotation)
{
   if (mode)
      current_mode(mode);
   if (rotation)
      *rotation = D3DDISPLAYROTATION_IDENTITY;
   return D3D_OK;
}
static HRESULT WINAPI present_stats(ID3DPresent *p, D3DPRESENTSTATS *stats) { return D3DERR_INVALIDCALL; }
static HRESULT WINAPI present_get_cursor(ID3DPresent *p, POINT *at) { return GetCursorPos(at) ? S_OK : D3DERR_DRIVERINTERNALERROR; }
static HRESULT WINAPI present_move_cursor(ID3DPresent *p, POINT *at)
{
   POINT now;
   if (GetCursorPos(&now) && now.x == at->x && now.y == at->y)
      return D3D_OK;
   return SetCursorPos(at->x, at->y) ? D3D_OK : D3DERR_DRIVERINTERNALERROR;
}
static HRESULT WINAPI present_cursor(ID3DPresent *base, void *bitmap, POINT *hot, BOOL show)
{
   struct present *p = from(base);
   if (bitmap) {
      static const unsigned char mask[32 * 32 / 8];
      ICONINFO info = {FALSE, hot ? hot->x : 0, hot ? hot->y : 0,
                       CreateBitmap(32, 32, 1, 1, mask), CreateBitmap(32, 32, 1, 32, bitmap)};
      HCURSOR cursor = info.hbmMask && info.hbmColor ? (HCURSOR)CreateIconIndirect(&info) : NULL;
      if (info.hbmMask)
         DeleteObject(info.hbmMask);
      if (info.hbmColor)
         DeleteObject(info.hbmColor);
      if (!cursor)
         return D3DERR_DRIVERINTERNALERROR;
      if (p->cursor)
         DestroyCursor(p->cursor);
      p->cursor = cursor;
   }
   SetCursor(show ? p->cursor : NULL);
   return D3D_OK;
}
static HRESULT WINAPI present_gamma(ID3DPresent *p, const D3DGAMMARAMP *ramp, HWND window) { return D3D_OK; }
static HRESULT WINAPI present_info(ID3DPresent *base, HWND window, int *w, int *h, int *depth)
{
   RECT r;
   if (!GetClientRect(window ? window : from(base)->window, &r))
      return D3DERR_DRIVERINTERNALERROR;
   *w = r.right;
   *h = r.bottom;
   *depth = 24;
   return D3D_OK;
}
static BOOL WINAPI present_occluded(ID3DPresent *base) { return from(base)->full && IsIconic(from(base)->window); }
static BOOL WINAPI present_mismatch(ID3DPresent *p) { return FALSE; }
static HANDLE WINAPI present_thread(ID3DPresent *p, void *entry, void *arg)
{
   return CreateThread(NULL, 0, (LPTHREAD_START_ROUTINE)entry, arg, 0, NULL);
}
static BOOL WINAPI present_join(ID3DPresent *p, HANDLE thread)
{
   DWORD code;
   while (GetExitCodeThread(thread, &code) && code == STILL_ACTIVE)
      WaitForSingleObject(thread, INFINITE);
   return CloseHandle(thread);
}
static HRESULT WINAPI present_params2(ID3DPresent *p, D3DPRESENT_PARAMETERS2 *params) { return D3D_OK; }
static BOOL WINAPI present_is_released(ID3DPresent *p, D3DWindowBuffer *buffer) { return TRUE; }
static HRESULT WINAPI present_wait(ID3DPresent *p) { return D3D_OK; }

static ID3DPresentVtbl present_vtbl = {
   present_query, present_add, present_release, present_params, present_no_dmabuf, present_destroy,
   present_released, present_front, present_buffer, present_raster, present_mode, present_stats,
   present_get_cursor, present_move_cursor, present_cursor, present_gamma, present_info,
   present_occluded, present_mismatch, present_thread, present_join, present_params2,
   present_is_released, present_wait,
};

static ID3DPresent *present_new(HWND focus)
{
   struct present *p = CALLOC_STRUCT(present);
   if (!p)
      return NULL;
   p->vtbl = &present_vtbl;
   p->refs = 1;
   p->focus = p->window = focus;
   return (ID3DPresent *)p;
}

D3DWindowBuffer *wxe_window_buffer(struct pipe_resource *res)
{
   struct pipe_resource *ref = NULL;
   pipe_resource_reference(&ref, res);
   return (D3DWindowBuffer *)ref;
}

// Hold the frame until its refresh tick. Never sleep to catch up.
static void pace(struct present *p)
{
   LARGE_INTEGER now, hz;
   if (!p->interval)
      return;
   QueryPerformanceFrequency(&hz);
   QueryPerformanceCounter(&now);
   LONGLONG step = hz.QuadPart * p->interval / 60;
   if (p->due.QuadPart <= now.QuadPart - step || p->due.QuadPart > now.QuadPart + step)
      p->due = now;
   while (now.QuadPart < p->due.QuadPart) {
      LONGLONG ms = (p->due.QuadPart - now.QuadPart) * 1000 / hz.QuadPart;
      Sleep(ms > 1 ? (DWORD)ms - 1 : 0);
      QueryPerformanceCounter(&now);
   }
   p->due.QuadPart += step;
}

HRESULT wxe_present(ID3DPresent *base, struct pipe_screen *screen, struct pipe_context *pipe,
                    D3DWindowBuffer *buffer, HWND window, const RECT *dst)
{
   static int stats = -1;
   struct present *p = from(base);
   if (!window)
      window = p->window;
   if (window == p->window)
      cover(p);
   struct target *target = &p->target[p->turn++ & 1];
   *target = (struct target){window, dst ? dst->left : 0, dst ? dst->top : 0};
   LARGE_INTEGER before, start, end, hz;
   QueryPerformanceCounter(&before);
   pace(p);
   QueryPerformanceCounter(&start);
   p->held += start.QuadPart - before.QuadPart;
   screen->flush_frontbuffer(screen, pipe, (struct pipe_resource *)buffer, 0, 0, target, 0, NULL);
   QueryPerformanceCounter(&end);
   p->shown += end.QuadPart - start.QuadPart;
   if (stats < 0) {
      char value[4];
      stats = GetEnvironmentVariableA("WXE_D3D9_STATS", value, sizeof value) != 0;
   }
   if (stats) {
      DWORD now = GetTickCount(), elapsed = now - p->since;
      p->frames++;
      if (elapsed >= 2000) {
         // Per frame: "output" hands the picture over, "full" and "reply"
         // wait for the renderer to take commands and to answer, "refresh"
         // waits for the screen. The rest of the frame is the program and
         // the translation of its calls. "output" can contain "full" and "reply".
         static struct wxe_pipe_figures last;
         struct wxe_pipe_figures f = wxe_pipe_figures;
         char line[200];
         QueryPerformanceFrequency(&hz);
         double us = 1000000.0 / hz.QuadPart / p->frames;
         snprintf(line, sizeof line,
                  "d3d9: %u.%u fps, output %u us, interval %u, full %u us, reply %u us, refresh %u us, "
                  "sent %u KB, received %u KB\n",
                  (unsigned)(p->frames * 1000 / elapsed), (unsigned)(p->frames * 10000 / elapsed % 10),
                  (unsigned)(p->shown * us), p->interval, (unsigned)((f.full - last.full) * us),
                  (unsigned)((f.reply - last.reply) * us), (unsigned)(p->held * us),
                  (unsigned)((f.sent - last.sent) / 1024 / p->frames),
                  (unsigned)((f.received - last.received) / 1024 / p->frames));
         last = f;
         if (p->since)
            OutputDebugStringA(line);
         p->since = now;
         p->frames = 0;
         p->shown = p->held = 0;
      }
   }
   return D3D_OK;
}

struct group {
   ID3DPresentGroupVtbl *vtbl;
   LONG refs;
   ID3DPresent *present;
};
static HRESULT WINAPI group_query(ID3DPresentGroup *g, REFIID iid, void **out)
{
   if (!out)
      return E_POINTER;
   *out = NULL;
   if (!same(iid, &iid_unknown))
      return E_NOINTERFACE;
   *out = g;
   ID3DPresentGroup_AddRef(g);
   return S_OK;
}
static ULONG WINAPI group_add(ID3DPresentGroup *g) { return InterlockedIncrement(&((struct group *)g)->refs); }
static ULONG WINAPI group_release(ID3DPresentGroup *base)
{
   struct group *g = (struct group *)base;
   ULONG refs = InterlockedDecrement(&g->refs);
   if (!refs) {
      ID3DPresent_Release(g->present);
      FREE(g);
   }
   return refs;
}
static UINT WINAPI group_heads(ID3DPresentGroup *g) { return 1; }
static HRESULT WINAPI group_get(ID3DPresentGroup *g, UINT index, ID3DPresent **out)
{
   if (index)
      return D3DERR_INVALIDCALL;
   *out = ((struct group *)g)->present;
   ID3DPresent_AddRef(*out);
   return D3D_OK;
}
static HRESULT WINAPI group_extra(ID3DPresentGroup *g, D3DPRESENT_PARAMETERS *pp, ID3DPresent **out)
{
   *out = present_new(pp->hDeviceWindow ? pp->hDeviceWindow : from(((struct group *)g)->present)->focus);
   return *out ? D3D_OK : E_OUTOFMEMORY;
}
static void WINAPI group_version(ID3DPresentGroup *g, int *major, int *minor)
{
   *major = 1;
   *minor = 4;
}
static ID3DPresentGroupVtbl group_vtbl = {
   group_query, group_add, group_release, group_heads, group_get, group_extra, group_version,
};
static ID3DPresentGroup *group_new(HWND focus)
{
   struct group *g = CALLOC_STRUCT(group);
   if (!g)
      return NULL;
   g->vtbl = &group_vtbl;
   g->refs = 1;
   g->present = present_new(focus);
   if (!g->present) {
      FREE(g);
      return NULL;
   }
   return (ID3DPresentGroup *)g;
}

// --------------------------------------------------------------- adapter

static ID3DAdapter9 *adapter;

static void context_destroy(struct d3dadapter9_context *ctx)
{
   ctx->hal->destroy(ctx->hal);
   FREE(ctx);
}

// The transport serves one renderer per process, so the adapter is kept.
static ID3DAdapter9 *open_adapter(void)
{
   static SRWLOCK lock = SRWLOCK_INIT;
   AcquireSRWLockExclusive(&lock);
   if (!adapter) {
      struct sw_winsys *sws = gdi_create_sw_winsys(target_open, target_close);
      struct virgl_winsys *vws = sws ? virgl_vtest_winsys_wrap(sws) : NULL;
      struct pipe_screen *screen = vws ? virgl_create_screen(vws, NULL) : NULL;
      struct d3dadapter9_context *ctx = screen ? CALLOC_STRUCT(d3dadapter9_context) : NULL;
      if (ctx) {
         D3DADAPTER_IDENTIFIER9 *id = &ctx->identifier;
         ctx->hal = ctx->ref = screen;
         ctx->destroy = context_destroy;
         ctx->vblank_mode = 1;
         ctx->csmt_force = -1;
         ctx->dynamic_texture_workaround = TRUE;
         ctx->memfd_virtualsizelimit = -1;
         ctx->override_vram_size = -1;
         snprintf(id->DeviceName, sizeof id->DeviceName, "\\\\.\\DISPLAY1");
         snprintf(id->Description, sizeof id->Description, "%s", screen->get_name(screen));
         id->VendorId = 0x10de;
         id->DeviceId = 0x13c2;
         d3d_match_vendor_id(id, 0x10de, 0x13c2, "NV124");
         d3d_fill_driver_version(id);
         /* Pair Nine's 13.4052 with the 9.18 prefix for the virtual adapter. */
         id->DriverVersionHighPart = 9 << 16 | 18;
         d3d_fill_cardname(id);
         id->DeviceIdentifier = (GUID){0xaeb2cdd4, 0x6e41, 0x43ea, {0x94, 0x1c, 0x83, 0x61, 0xcc, 0x76, 0x07, 0x81}};
         if (FAILED(NineAdapter9_new(ctx, (struct NineAdapter9 **)&adapter)))
            adapter = NULL;
      }
   }
   ReleaseSRWLockExclusive(&lock);
   return adapter;
}

struct d3d9 {
   IDirect3D9ExVtbl *vtbl;
   LONG refs;
   bool ex;
};

static HRESULT WINAPI d3d_query(IDirect3D9Ex *This, REFIID iid, void **out)
{
   if (!out)
      return E_POINTER;
   *out = NULL;
   if (!same(iid, &iid_unknown) && !same(iid, &iid_d3d9) && !(((struct d3d9 *)This)->ex && same(iid, &iid_d3d9ex)))
      return E_NOINTERFACE;
   *out = This;
   IDirect3D9Ex_AddRef(This);
   return S_OK;
}
static ULONG WINAPI d3d_add(IDirect3D9Ex *This) { return InterlockedIncrement(&((struct d3d9 *)This)->refs); }
static ULONG WINAPI d3d_release(IDirect3D9Ex *This)
{
   ULONG refs = InterlockedDecrement(&((struct d3d9 *)This)->refs);
   if (!refs)
      FREE(This);
   return refs;
}
static HRESULT WINAPI d3d_software(IDirect3D9Ex *This, void *init) { return D3DERR_INVALIDCALL; }
static UINT WINAPI d3d_count(IDirect3D9Ex *This) { return 1; }
#define FIRST(index) do { if (index) return D3DERR_INVALIDCALL; } while (0)
static HRESULT WINAPI d3d_identifier(IDirect3D9Ex *This, UINT n, DWORD flags, D3DADAPTER_IDENTIFIER9 *out)
{
   FIRST(n);
   return ID3DAdapter9_GetAdapterIdentifier(adapter, flags, out);
}
static bool next_mode(DWORD *index, D3DDISPLAYMODEEX *out)
{
   DEVMODEW mode = {.dmSize = sizeof mode};
   while (EnumDisplaySettingsW(NULL, (*index)++, &mode)) {
      if (mode.dmBitsPerPel != 32)
         continue;
      *out = (D3DDISPLAYMODEEX){sizeof *out, mode.dmPelsWidth, mode.dmPelsHeight, mode.dmDisplayFrequency,
                                D3DFMT_X8R8G8B8, D3DSCANLINEORDERING_PROGRESSIVE};
      return true;
   }
   return false;
}
static UINT count_modes(D3DFORMAT format)
{
   D3DDISPLAYMODEEX mode;
   DWORD index = 0;
   UINT n = 0;
   if (format == D3DFMT_X8R8G8B8)
      while (next_mode(&index, &mode))
         n++;
   return n;
}
static HRESULT get_mode(D3DFORMAT format, UINT n, D3DDISPLAYMODEEX *out)
{
   DWORD index = 0;
   if (!out)
      return D3DERR_INVALIDCALL;
   if (format != D3DFMT_X8R8G8B8)
      return D3DERR_NOTAVAILABLE;
   while (next_mode(&index, out))
      if (!n--)
         return D3D_OK;
   return D3DERR_INVALIDCALL;
}
static UINT WINAPI d3d_mode_count(IDirect3D9Ex *This, UINT n, D3DFORMAT format) { return n ? 0 : count_modes(format); }
static void narrow(D3DDISPLAYMODE *out, const D3DDISPLAYMODEEX *in)
{
   *out = (D3DDISPLAYMODE){in->Width, in->Height, in->RefreshRate, in->Format};
}
static HRESULT WINAPI d3d_mode(IDirect3D9Ex *This, UINT n, D3DFORMAT format, UINT index, D3DDISPLAYMODE *out)
{
   D3DDISPLAYMODEEX mode;
   FIRST(n);
   HRESULT hr = out ? get_mode(format, index, &mode) : D3DERR_INVALIDCALL;
   if (SUCCEEDED(hr))
      narrow(out, &mode);
   return hr;
}
static HRESULT WINAPI d3d_current(IDirect3D9Ex *This, UINT n, D3DDISPLAYMODE *out)
{
   D3DDISPLAYMODEEX mode;
   if (n || !out)
      return D3DERR_INVALIDCALL;
   current_mode(&mode);
   narrow(out, &mode);
   return D3D_OK;
}
static HRESULT WINAPI d3d_type(IDirect3D9Ex *This, UINT n, D3DDEVTYPE type, D3DFORMAT display, D3DFORMAT back, BOOL windowed)
{
   FIRST(n);
   return ID3DAdapter9_CheckDeviceType(adapter, type, display, back, windowed);
}
static HRESULT WINAPI d3d_format(IDirect3D9Ex *This, UINT n, D3DDEVTYPE type, D3DFORMAT display, DWORD usage, D3DRESOURCETYPE res, D3DFORMAT format)
{
   FIRST(n);
   return ID3DAdapter9_CheckDeviceFormat(adapter, type, display, usage, res, format);
}
static HRESULT WINAPI d3d_samples(IDirect3D9Ex *This, UINT n, D3DDEVTYPE type, D3DFORMAT format, BOOL windowed, D3DMULTISAMPLE_TYPE samples, DWORD *quality)
{
   FIRST(n);
   return ID3DAdapter9_CheckDeviceMultiSampleType(adapter, type, format, windowed, samples, quality);
}
static HRESULT WINAPI d3d_depth(IDirect3D9Ex *This, UINT n, D3DDEVTYPE type, D3DFORMAT display, D3DFORMAT target, D3DFORMAT depth)
{
   FIRST(n);
   return ID3DAdapter9_CheckDepthStencilMatch(adapter, type, display, target, depth);
}
static HRESULT WINAPI d3d_convert(IDirect3D9Ex *This, UINT n, D3DDEVTYPE type, D3DFORMAT source, D3DFORMAT target)
{
   FIRST(n);
   return ID3DAdapter9_CheckDeviceFormatConversion(adapter, type, source, target);
}
static HRESULT WINAPI d3d_caps(IDirect3D9Ex *This, UINT n, D3DDEVTYPE type, D3DCAPS9 *caps)
{
   FIRST(n);
   return ID3DAdapter9_GetDeviceCaps(adapter, type, caps);
}
static HMONITOR WINAPI d3d_monitor(IDirect3D9Ex *This, UINT n)
{
   return n ? NULL : MonitorFromPoint((POINT){0, 0}, MONITOR_DEFAULTTOPRIMARY);
}
static HRESULT WINAPI d3d_device(IDirect3D9Ex *This, UINT n, D3DDEVTYPE type, HWND focus, DWORD flags, D3DPRESENT_PARAMETERS *pp, IDirect3DDevice9 **out)
{
   if (n || !pp || !out || (!focus && !pp->hDeviceWindow))
      return D3DERR_INVALIDCALL;
   ID3DPresentGroup *group = group_new(focus ? focus : pp->hDeviceWindow);
   if (!group)
      return E_OUTOFMEMORY;
   HRESULT hr = ID3DAdapter9_CreateDevice(adapter, n, type, focus, flags, pp, (IDirect3D9 *)This, group, out);
   if (FAILED(hr)) // a complete device owns the group
      ID3DPresentGroup_Release(group);
   return hr;
}
static UINT WINAPI d3d_mode_count_ex(IDirect3D9Ex *This, UINT n, const D3DDISPLAYMODEFILTER *filter)
{
   return n || !filter ? 0 : count_modes(filter->Format);
}
static HRESULT WINAPI d3d_mode_ex(IDirect3D9Ex *This, UINT n, const D3DDISPLAYMODEFILTER *filter, UINT index, D3DDISPLAYMODEEX *out)
{
   return n || !filter ? D3DERR_INVALIDCALL : get_mode(filter->Format, index, out);
}
static HRESULT WINAPI d3d_current_ex(IDirect3D9Ex *This, UINT n, D3DDISPLAYMODEEX *out, D3DDISPLAYROTATION *rotation)
{
   FIRST(n);
   return present_mode(NULL, out, rotation);
}
static HRESULT WINAPI d3d_device_ex(IDirect3D9Ex *This, UINT n, D3DDEVTYPE type, HWND focus, DWORD flags, D3DPRESENT_PARAMETERS *pp, D3DDISPLAYMODEEX *mode, IDirect3DDevice9Ex **out)
{
   if (n || !pp || !out || (!focus && !pp->hDeviceWindow))
      return D3DERR_INVALIDCALL;
   ID3DPresentGroup *group = group_new(focus ? focus : pp->hDeviceWindow);
   if (!group)
      return E_OUTOFMEMORY;
   HRESULT hr = ID3DAdapter9_CreateDeviceEx(adapter, n, type, focus, flags, pp, mode, This, group, out);
   if (FAILED(hr)) // a complete device owns the group
      ID3DPresentGroup_Release(group);
   return hr;
}
static HRESULT WINAPI d3d_luid(IDirect3D9Ex *This, UINT n, LUID *luid)
{
   if (n || !luid)
      return D3DERR_INVALIDCALL;
   *luid = (LUID){1, 0};
   return D3D_OK;
}
static IDirect3D9ExVtbl d3d_vtbl = {
   d3d_query, d3d_add, d3d_release, d3d_software, d3d_count, d3d_identifier, d3d_mode_count, d3d_mode,
   d3d_current, d3d_type, d3d_format, d3d_samples, d3d_depth, d3d_convert, d3d_caps, d3d_monitor,
   d3d_device, d3d_mode_count_ex, d3d_mode_ex, d3d_current_ex, d3d_device_ex, d3d_luid,
};
static HRESULT d3d_new(UINT version, bool ex, void **out)
{
   *out = NULL;
   if ((version & 0x7fffffff) != D3D_SDK_VERSION || !open_adapter())
      return D3DERR_NOTAVAILABLE;
   struct d3d9 *d = CALLOC_STRUCT(d3d9);
   if (!d)
      return E_OUTOFMEMORY;
   *d = (struct d3d9){&d3d_vtbl, 1, ex};
   *out = d;
   return D3D_OK;
}

IDirect3D9 *WINAPI Direct3DCreate9(UINT version)
{
   void *out;
   d3d_new(version, false, &out);
   return out;
}
HRESULT WINAPI Direct3DCreate9Ex(UINT version, IDirect3D9Ex **out)
{
   return out ? d3d_new(version, true, (void **)out) : D3DERR_INVALIDCALL;
}
int WINAPI D3DPERF_BeginEvent(D3DCOLOR color, LPCWSTR name) { return -1; }
int WINAPI D3DPERF_EndEvent(void) { return -1; }
DWORD WINAPI D3DPERF_GetStatus(void) { return 0; }
BOOL WINAPI D3DPERF_QueryRepeatFrame(void) { return FALSE; }
void WINAPI D3DPERF_SetMarker(D3DCOLOR color, LPCWSTR name) {}
void WINAPI D3DPERF_SetOptions(DWORD options) {}
void WINAPI D3DPERF_SetRegion(D3DCOLOR color, LPCWSTR name) {}
