// SPDX-License-Identifier: MIT
// CreateDC names shared by the PE32+ and PE32 GDI runtimes.
#pragma once
#include <stdint.h>

static int display_name_is(const void *name, int wide, const char *expected) {
  for (unsigned i = 0;; ++i) {
    unsigned ch = wide ? ((const uint16_t *)name)[i] : ((const uint8_t *)name)[i];
    if (ch >= 'a' && ch <= 'z') ch -= 'a' - 'A';
    if (ch != (unsigned char)expected[i]) return 0;
    if (!ch) return 1;
  }
}

// The screen is "DISPLAY" with an optional monitor name, or the monitor name
// in either argument. An empty string counts as an omitted argument.
static int display_dc_name(const void *driver, const void *device, int wide) {
  static const char monitor[] = "\\\\.\\DISPLAY1";
  if (driver && display_name_is(driver, wide, "")) driver = 0;
  if (device && display_name_is(device, wide, "")) device = 0;
  if (device && !display_name_is(device, wide, monitor)) return 0;
  if (!driver) return device != 0;
  return display_name_is(driver, wide, "DISPLAY") || display_name_is(driver, wide, monitor);
}
