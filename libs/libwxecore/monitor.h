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

// DEVMODEW through dmDisplayFrequency. Modes belong to this process and are
// stretched over the monitor. Leave driver-private bytes untouched.
enum { CAP_MODE = 0x10000, CAP_SET_MODE = 0x10001, CAP_CARD = 0x10002 };
typedef struct {
  uint16_t device[32], spec, driver, size, extra;
  uint32_t fields;
  int32_t x, y;
  uint32_t orientation, fixed_output;
  uint16_t printer[5], form[32], dpi;
  uint32_t bits, width, height, flags, frequency;
} DisplayModeW;
_Static_assert(sizeof(DisplayModeW) == 188, "DEVMODEW display prefix");

int MONITOR_API(EnumDisplaySettingsW, 12) EnumDisplaySettingsW(const uint16_t *device, uint32_t index, DisplayModeW *mode) {
  if (!mode)
    return 0;
  // Programs also pass an uninitialized record. Every declaration of the
  // structure holds the display prefix, so fill exactly that much then.
  if (mode->size < sizeof(*mode) || mode->size > 220)
    mode->size = sizeof(*mode);
  static const char name[] = "\\\\.\\DISPLAY1";
  if (device) {
    for (unsigned i = 0; i < sizeof name; ++i) {
      unsigned c = device[i];
      if (c >= 'a' && c <= 'z') c -= 32;
      if (c != (unsigned)name[i]) return 0;
    }
  }
  // ENUM_CURRENT_SETTINGS, ENUM_REGISTRY_SETTINGS, or a list index.
  Rect screen = screen_rect();
  uint32_t dims = index == 0xffffffff ? (uint32_t)screen.right | (uint32_t)screen.bottom << 16
                                      : display_mode_cap(CAP_MODE, index == 0xfffffffe ? 0xffffffff : index);
  if (!(dims & 0xffff) || !(dims >> 16))
    return 0;
  unsigned size = mode->size;
  for (unsigned i = 0; i < size && i < 220; ++i)
    ((unsigned char *)mode)[i] = 0;
  mode->size = size;
  mode->spec = 0x401;
  for (unsigned i = 0; i < sizeof name; ++i)
    mode->device[i] = name[i];
  mode->fields = 0x7c00a0; // position, orientation, depth, width, height, flags, frequency
  mode->x = screen.left;
  mode->y = screen.top;
  mode->width = dims & 0xffff;
  mode->height = dims >> 16;
  mode->bits = WxeGetDisplayCaps(12);
  mode->frequency = display_frequency();
  return 1;
}

// The ANSI form has two 32-byte names instead of UTF-16 arrays.
typedef struct {
  char device[32];
  uint16_t spec, driver, size, extra;
  uint32_t fields;
  int32_t x, y;
  uint32_t orientation, fixed_output;
  uint16_t printer[5];
  char form[32];
  uint16_t dpi;
  uint32_t bits, width, height, flags, frequency;
} DisplayModeA;
_Static_assert(sizeof(DisplayModeA) == 124, "DEVMODEA display prefix");

int MONITOR_API(EnumDisplaySettingsA, 12) EnumDisplaySettingsA(const char *device, uint32_t index, DisplayModeA *mode) {
  if (!mode)
    return 0;
  if (mode->size < sizeof(*mode) || mode->size > 156)
    mode->size = sizeof(*mode); // Same rule as the wide form.
  uint16_t name[32];
  if (device) {
    for (unsigned i = 0; i < 32; ++i) {
      name[i] = (unsigned char)device[i];
      if (!name[i])
        break;
    }
  }
  DisplayModeW wide;
  wide.size = sizeof(wide);
  if (!EnumDisplaySettingsW(device ? name : 0, index, &wide))
    return 0;
  unsigned size = mode->size;
  for (unsigned i = 0; i < size && i < 156; ++i)
    ((unsigned char *)mode)[i] = 0;
  for (unsigned i = 0; i < 32; ++i)
    mode->device[i] = (char)wide.device[i];
  mode->size = size;
  mode->spec = wide.spec;
  mode->fields = wide.fields;
  mode->x = wide.x;
  mode->y = wide.y;
  mode->orientation = wide.orientation;
  mode->bits = wide.bits;
  mode->width = wide.width;
  mode->height = wide.height;
  mode->flags = wide.flags;
  mode->frequency = wide.frequency;
  return 1;
}
