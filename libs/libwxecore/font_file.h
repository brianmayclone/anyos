// SPDX-License-Identifier: MIT
// The file of the installed system font, for GDI and DirectWrite.
static int font_read(Handle file, void *out, unsigned count) {
  while (count) {
    unsigned n = 0;
    if (!ReadFile(file, out, count < 65536 ? count : 65536, &n, NULL) || !n || n > count)
      return 0;
    count -= n;
    out = (uint8_t *)out + n;
  }
  return 1;
}

// TrueType directory offsets and lengths are big-endian. The caller
// passes the four tag bytes in memory order (e.g. 0x64616568 for head).
unsigned wxe_font_data(uint32_t tag, uint32_t offset, void *out, unsigned count) {
  Handle file = CreateFileW(u"C:\\Windows\\Fonts\\wxe-inter.ttf", 0x80000000u, 1, NULL, 3, 0, 0);
  if (file == UINTPTR_MAX || !file) return UINT32_MAX;
  unsigned result = UINT32_MAX;
  uint64_t size;
  uint8_t header[12];
  if (!GetFileSizeEx(file, &size) || size < 12 || size > 64 * 1024 * 1024 ||
      !font_read(file, header, sizeof header) ||
      header[0] || header[1] != 1 || header[2] || header[3])
    goto done;
  uint32_t start = 0, length = (uint32_t)size;
  if (tag) {
    uint32_t entries = header[4] * 256u + header[5];
    uint32_t table[4];
    if (entries > 4096 || 12 + entries * 16 > size) goto done;
    for (unsigned i = 0; i < entries; ++i) {
      if (!font_read(file, table, sizeof table)) goto done;
      if (table[0] == tag) {
        start = __builtin_bswap32(table[2]);
        length = __builtin_bswap32(table[3]);
        break;
      }
    }
    if (start < 12 + entries * 16 || start > size || length > size - start) goto done;
  }
  if (offset > length) goto done;
  length -= offset;
  if (!out) result = length;
  else if (SetFilePointerEx(file, start + offset, NULL, 0)) {
    if (count > length) count = length;
    if (font_read(file, out, count)) result = count;
  }
done:
  CloseHandle(file);
  return result;
}
