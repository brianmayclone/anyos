// SPDX-License-Identifier: MIT
// Both WXE ABIs expose the primary desktop, including compositor insets.
#pragma once
#ifdef _M_IX86
#define MONITOR_API(name, size) WIN(name, size)
extern int __stdcall SystemParametersInfoW(uint32_t, uint32_t, uint32_t *, uint32_t);
#else
#define MONITOR_API(name, size) EXPORT
extern int SystemParametersInfoW(uint32_t, uint32_t, uint32_t *, uint32_t);
#endif
typedef struct {
  uint32_t size;
  Rect monitor, work;
  uint32_t flags;
} MonitorInfo;
uintptr_t MONITOR_API(MonitorFromRect, 8) MonitorFromRect(const Rect *r, unsigned flags) {
  if (!r || flags > 2)
    return 0;
  // DEFAULTTOPRIMARY and DEFAULTTONEAREST always select our sole monitor.
  if (flags)
    return 1;
  Rect screen = screen_rect();
  return r->left < r->right && r->top < r->bottom &&
         r->left < screen.right && r->right > screen.left &&
         r->top < screen.bottom && r->bottom > screen.top;
}

static int monitor_info(uintptr_t monitor, MonitorInfo *info, int wide) {
  if (monitor != 1 || !info)
    return 0;
  unsigned extra = wide ? 64 : 32;
  if (info->size != sizeof(*info) && info->size != sizeof(*info) + extra)
    return 0;
  uint32_t work[4];
  if (!SystemParametersInfoW(0x30, 0, work, 0))
    return 0;
  info->monitor = screen_rect();
  info->work = (Rect){work[0], work[1], work[2], work[3]};
  info->flags = 1; // MONITORINFOF_PRIMARY
  if (info->size > sizeof(*info)) {
    const char name[] = "\\\\.\\DISPLAY1";
    for (unsigned i = 0; i < sizeof(name); ++i) {
      if (wide)
        ((uint16_t *)(info + 1))[i] = name[i];
      else
        ((char *)(info + 1))[i] = name[i];
    }
  }
  return 1;
}
int MONITOR_API(GetMonitorInfoA, 8) GetMonitorInfoA(uintptr_t monitor, MonitorInfo *info) {
  return monitor_info(monitor, info, 0);
}
int MONITOR_API(GetMonitorInfoW, 8) GetMonitorInfoW(uintptr_t monitor, MonitorInfo *info) {
  return monitor_info(monitor, info, 1);
}
#undef MONITOR_API
