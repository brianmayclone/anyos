// SPDX-License-Identifier: MIT
// Win64 CCD describes WXE's single active logical display. The compositor
// supplies a source mode, but no physical encoder, EDID or scan-out timings.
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
typedef struct {
  uint32_t type, id;
  DisplayLuid adapter;
  union {
    struct { uint32_t width, height, format; int32_t x, y; } source;
    uint64_t signal[6];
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

extern uint64_t wxe_display_luid(void);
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

EXPORT int GetDisplayConfigBufferSizes(unsigned flags, unsigned *paths, unsigned *modes) {
  if (!paths || !modes) return 87;
  int status = display_query_flags(flags);
  if (status) return status;
  *paths = *modes = 1;
  return 0;
}

EXPORT int QueryDisplayConfig(unsigned flags, unsigned *paths, DisplayPath *path,
                              unsigned *modes, DisplayConfigMode *mode, unsigned *topology) {
  int status = display_query_flags(flags);
  if (status) return status;
  if (!paths || !modes || !path || !mode || topology) return 87;
  if (!*paths || !*modes) return 122;
  Rect rect = screen_rect();
  if (rect.right <= rect.left || rect.bottom <= rect.top || WxeGetDisplayCaps(12) != 32)
    return 50;
  DisplayLuid adapter = display_adapter();
  *path = (DisplayPath){
    .source = {.adapter = adapter, .status = 1},
    // No target signal mode. Refresh 0/0 asks for the default refresh.
    .target = {.adapter = adapter, .mode = UINT32_MAX, .technology = 17,
               .rotation = 1, .scaling = 1, .available = 1, .status = 1},
    .flags = 1
  };
  *mode = (DisplayConfigMode){
    .type = 1, .adapter = adapter,
    .value.source = {rect.right - rect.left, rect.bottom - rect.top, 4, rect.left, rect.top}
  };
  *paths = *modes = 1;
  return 0;
}

EXPORT int DisplayConfigGetDeviceInfo(DisplayHeader *request) {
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
