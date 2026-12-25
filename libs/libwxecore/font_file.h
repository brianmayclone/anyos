// SPDX-License-Identifier: MIT
// The file of the installed system font, for GDI and DirectWrite. It stays
// mapped once it was needed: a process that gives up its rights later, like
// the page process of a browser, must still be able to draw text.
#ifdef _M_IX86
Handle CreateFileMappingW(Handle, const void *, unsigned, unsigned, unsigned, const uint16_t *);
void *MapViewOfFile(Handle, unsigned, unsigned, unsigned, size_t);
int UnmapViewOfFile(const void *);
#else
IMPORT Handle CreateFileMappingW(Handle, const void *, unsigned, unsigned, unsigned, const uint16_t *);
IMPORT void *MapViewOfFile(Handle, unsigned, unsigned, unsigned, size_t);
IMPORT int UnmapViewOfFile(const void *);
#endif

static const uint8_t *font_view(uint32_t *bytes) {
  static const uint8_t *view;
  static uint32_t length; // written before the view is published
  const uint8_t *data = __atomic_load_n(&view, __ATOMIC_ACQUIRE);
  if (!data) {
    Handle file = CreateFileW(u"C:\\Windows\\Fonts\\wxe-inter.ttf", 0x80000000u, 1, NULL, 3, 0, 0);
    if (file == UINTPTR_MAX || !file) return NULL;
    uint64_t size;
    if (GetFileSizeEx(file, &size) && size >= 12 && size <= 64 * 1024 * 1024) {
      Handle mapping = CreateFileMappingW(file, NULL, 2, 0, 0, NULL); // PAGE_READONLY
      if (mapping) {
        data = MapViewOfFile(mapping, 4, 0, 0, 0); // FILE_MAP_READ
        CloseHandle(mapping);
      }
    }
    CloseHandle(file);
    if (!data) return NULL;
    if (data[0] || data[1] != 1 || data[2] || data[3]) {
      UnmapViewOfFile(data);
      return NULL;
    }
    const uint8_t *first = NULL;
    __atomic_store_n(&length, (uint32_t)size, __ATOMIC_RELAXED);
    if (!__atomic_compare_exchange_n(&view, &first, data, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
      UnmapViewOfFile(data); // another thread was faster
      data = first;
    }
  }
  *bytes = __atomic_load_n(&length, __ATOMIC_RELAXED);
  return data;
}

// TrueType directory offsets and lengths are big-endian. The caller
// passes the four tag bytes in memory order (e.g. 0x64616568 for head).
unsigned wxe_font_data(uint32_t tag, uint32_t offset, void *out, unsigned count) {
  uint32_t size = 0, start = 0;
  const uint8_t *data = font_view(&size);
  if (!data) return UINT32_MAX;
  uint32_t length = size;
  if (tag) {
    uint32_t entries = data[4] * 256u + data[5], table[4];
    if (entries > 4096 || 12 + entries * 16 > size) return UINT32_MAX;
    for (unsigned i = 0; i < entries; ++i) {
      __builtin_memcpy(table, data + 12 + i * 16, sizeof table);
      if (table[0] == tag) {
        start = __builtin_bswap32(table[2]);
        length = __builtin_bswap32(table[3]);
        break;
      }
    }
    if (start < 12 + entries * 16 || start > size || length > size - start) return UINT32_MAX;
  }
  if (offset > length) return UINT32_MAX;
  length -= offset;
  if (!out) return length;
  if (count > length) count = length;
  __builtin_memcpy(out, data + start + offset, count);
  return count;
}
