// SPDX-License-Identifier: MIT
// CCD describes WXE's single active logical display. The compositor
// supplies a source mode and a refresh rate, but no physical encoder or EDID.
// The target mode has the size of the picture without blanking intervals.
typedef struct { uint32_t low, high; } DisplayLuid;
typedef struct {
  DisplayLuid adapter;
  uint32_t id, mode, status;
} DisplaySource;
typedef struct {
  DisplayLuid adapter;
  uint32_t id, mode, technology, rotation, scaling;
  uint32_t numerator, denominator, ordering, available, status;
} DisplayTarget;
typedef struct {
  DisplaySource source;
  DisplayTarget target;
  uint32_t flags;
} DisplayPath;
typedef struct { uint32_t numerator, denominator; } DisplayRatio;
typedef struct {
  uint32_t type, id;
  DisplayLuid adapter;
  union {
    struct { uint32_t width, height, format; int32_t x, y; } source;
    struct {
      uint64_t pixels;
      DisplayRatio rows, pictures;
      uint32_t active[2], total[2], standard, ordering;
    } target;
  } value;
} DisplayConfigMode;
typedef struct {
  uint32_t type, bytes;
  DisplayLuid adapter;
  uint32_t id;
} DisplayHeader;
typedef struct {
  DisplayHeader header;
  uint32_t flags, technology;
  uint16_t manufacturer, product;
  uint32_t connector;
  uint16_t name[64], path[128];
} DisplayTargetName;
_Static_assert(sizeof(DisplayPath) == 72, "DISPLAYCONFIG_PATH_INFO");
_Static_assert(sizeof(DisplayConfigMode) == 64, "DISPLAYCONFIG_MODE_INFO");
_Static_assert(sizeof(DisplayHeader) == 20, "DISPLAYCONFIG_DEVICE_INFO_HEADER");
_Static_assert(sizeof(DisplayTargetName) == 420, "DISPLAYCONFIG_TARGET_DEVICE_NAME");

#ifndef _M_IX86
extern uint64_t wxe_display_luid(void);
#endif
static DisplayLuid display_adapter(void) {
  uint64_t id = wxe_display_luid();
  return (DisplayLuid){(uint32_t)id, (uint32_t)(id >> 32)};
}

static int display_query_flags(unsigned flags) {
  // Virtual-mode and virtual-refresh aware callers also accept legacy paths.
  // WXE has no HMDs. QDC_INCLUDE_HMD is only valid for active queries.
  unsigned kind = flags & 7;
  if (flags & ~0x77u || ((flags & 0x20) && kind != 2)) return 87;
  if (kind == 4) return 50; // no persistent display topology database
  return kind == 1 || kind == 2 ? 0 : 87;
}

int MONITOR_API(GetDisplayConfigBufferSizes, 12) GetDisplayConfigBufferSizes(unsigned flags, unsigned *paths, unsigned *modes) {
  if (!paths || !modes) return 87;
  int status = display_query_flags(flags);
  if (status) return status;
  *paths = 1;
  *modes = 2; // source and target
  return 0;
}

int MONITOR_API(QueryDisplayConfig, 24) QueryDisplayConfig(unsigned flags, unsigned *paths, DisplayPath *path,
                              unsigned *modes, DisplayConfigMode *mode, unsigned *topology) {
  int status = display_query_flags(flags);
  if (status) return status;
  if (!paths || !modes || !path || !mode || topology) return 87;
  if (!*paths || *modes < 2) return 122;
  Rect rect = screen_rect();
  if (rect.right <= rect.left || rect.bottom <= rect.top || WxeGetDisplayCaps(12) != 32)
    return 50;
  DisplayLuid adapter = display_adapter();
  const uint32_t w = rect.right - rect.left, h = rect.bottom - rect.top, hz = display_frequency();
  *path = (DisplayPath){
    .source = {.adapter = adapter, .status = 1},
    .target = {.adapter = adapter, .mode = 1, .technology = 17, .rotation = 1, .scaling = 1,
               .numerator = hz, .denominator = 1, .ordering = 1, .available = 1, .status = 1},
    .flags = 1
  };
  mode[0] = (DisplayConfigMode){
    .type = 1, .adapter = adapter,
    .value.source = {w, h, 4, rect.left, rect.top}
  };
  // Unity takes the refresh rate from here without a look at the path.
  mode[1] = (DisplayConfigMode){
    .type = 2, .adapter = adapter,
    .value.target = {.pixels = (uint64_t)w * h * hz, .rows = {h * hz, 1}, .pictures = {hz, 1},
                     .active = {w, h}, .total = {w, h}, .standard = 255, .ordering = 1} // other, progressive
  };
  *paths = 1;
  *modes = 2;
  return 0;
}

int MONITOR_API(DisplayConfigGetDeviceInfo, 4) DisplayConfigGetDeviceInfo(DisplayHeader *request) {
  if (!request || request->bytes < sizeof *request || request->id) return 87;
  DisplayLuid adapter = display_adapter();
  if (request->adapter.low != adapter.low || request->adapter.high != adapter.high) return 87;
  switch (request->type) {
    case 1: {
      if (request->bytes < sizeof *request + 64) return 122;
      static const uint16_t source[32] = L"\\\\.\\DISPLAY1";
      __builtin_memcpy(request + 1, source, sizeof source);
      return 0;
    }
    case 2: {
      if (request->bytes < sizeof(DisplayTargetName)) return 122;
      DisplayTargetName *target = (DisplayTargetName *)request;
      *target = (DisplayTargetName){.header = *request, .technology = 17, .name = L"anyOS virtual display"};
      return 0;
    }
    case 6: // DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_BASE_TYPE
      if (request->bytes < sizeof *request + 4) return 122;
      *(uint32_t *)(request + 1) = 17; // INDIRECT_VIRTUAL
      return 0;
    default: return 50;
  }
}

// EnumDisplayDevices reports the one adapter and its virtual monitor, with
// the same names as GetMonitorInfo and DisplayConfigGetDeviceInfo.
typedef struct {
  uint32_t bytes;
  uint16_t name[32], text[128];
  uint32_t flags;
  uint16_t id[128], key[128];
} DisplayDeviceW;
_Static_assert(sizeof(DisplayDeviceW) == 840, "DISPLAY_DEVICEW");
typedef struct {
  uint32_t bytes;
  char name[32], text[128];
  uint32_t flags;
  char id[128], key[128];
} DisplayDeviceA;
_Static_assert(sizeof(DisplayDeviceA) == 424, "DISPLAY_DEVICEA");

static uint16_t *display_hex(uint16_t *out, const char *name, uint32_t value, int digits) {
  while (*name) *out++ = (uint8_t)*name++;
  while (digits--) *out++ = (uint8_t)"0123456789ABCDEF"[value >> 4 * digits & 15];
  return out;
}
// Programs look for VEN_ and DEV_ in here to tell the maker of the card.
static void display_card(uint16_t id[128]) {
  uint32_t card = display_mode_cap(CAP_CARD, 0);
  if (!card) return;
  id = display_hex(id, "PCI\\VEN_", card & 0xffff, 4);
  id = display_hex(id, "&DEV_", card >> 16, 4);
  id = display_hex(id, "&SUBSYS_", display_mode_cap(CAP_CARD, 1), 8);
  *display_hex(id, "&REV_", display_mode_cap(CAP_CARD, 2), 2) = 0;
}

static int display_device(const void *device, unsigned index, int wide, DisplayDeviceW *out) {
  if (index || (device && !display_name_is(device, wide, "\\\\.\\DISPLAY1"))) return 0;
  *out = device
    ? (DisplayDeviceW){.name = L"\\\\.\\DISPLAY1\\Monitor0", .text = L"anyOS virtual display",
                       .flags = 3} // DISPLAY_DEVICE_ACTIVE | ATTACHED
    : (DisplayDeviceW){.name = L"\\\\.\\DISPLAY1", .text = L"anyOS display adapter",
                       .flags = 5}; // ATTACHED_TO_DESKTOP | PRIMARY_DEVICE
  if (!device) display_card(out->id);
  return 1;
}

int MONITOR_API(EnumDisplayDevicesW, 16) EnumDisplayDevicesW(const uint16_t *device, unsigned index, DisplayDeviceW *out,
                               unsigned flags) {
  (void)flags;
  if (!out || out->bytes < sizeof *out) return 0;
  unsigned bytes = out->bytes;
  if (!display_device(device, index, 1, out)) return 0;
  out->bytes = bytes;
  return 1;
}

int MONITOR_API(EnumDisplayDevicesA, 16) EnumDisplayDevicesA(const char *device, unsigned index, DisplayDeviceA *out,
                               unsigned flags) {
  (void)flags;
  DisplayDeviceW wide;
  if (!out || out->bytes < sizeof *out || !display_device(device, index, 0, &wide)) return 0;
  // Every string above is ASCII.
  for (unsigned i = 0; i < 32; ++i) out->name[i] = (char)wide.name[i];
  for (unsigned i = 0; i < 128; ++i) {
    out->text[i] = (char)wide.text[i];
    out->id[i] = (char)wide.id[i];
    out->key[i] = 0;
  }
  out->flags = wide.flags;
  return 1;
}

// EDS_RAWMODE and EDS_ROTATEDMODE only widen the list of enumerated modes.
// The one active mode has no such variants.
int MONITOR_API(EnumDisplaySettingsExW, 16) EnumDisplaySettingsExW(const uint16_t *device, uint32_t index, DisplayModeW *mode,
                                  unsigned flags) {
  (void)flags;
  return EnumDisplaySettingsW(device, index, mode);
}
int MONITOR_API(EnumDisplaySettingsExA, 16) EnumDisplaySettingsExA(const char *device, uint32_t index, DisplayModeA *mode,
                                  unsigned flags) {
  (void)flags;
  return EnumDisplaySettingsA(device, index, mode);
}
