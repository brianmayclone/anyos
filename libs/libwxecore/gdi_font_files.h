// SPDX-License-Identifier: MIT
IMPORT Handle CreateFileW(const uint16_t *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
IMPORT int GetFileSizeEx(Handle, uint64_t *);
IMPORT int SetFilePointerEx(Handle, int64_t, uint64_t *, unsigned);
IMPORT int ReadFile(Handle, void *, unsigned, unsigned *, void *);
IMPORT int CloseHandle(Handle);

#include "win32/private_font_store.h"
#include "win32/private_font_files.h"

EXPORT int AddFontResourceExW(const u16 *path, u32 flags, void *reserved) {
  if (!(flags & 0x10)) {
    SetLastError(87);
    return 0;
  }
  return add_file_font(path, flags, reserved);
}
EXPORT int RemoveFontResourceExW(const u16 *path, u32 flags, void *reserved) {
  if (!(flags & 0x10)) {
    SetLastError(87);
    return 0;
  }
  return remove_file_font(path, flags, reserved);
}

#include "font_file.h"
unsigned wxe_fixed_data(uint32_t, uint32_t, void *, unsigned);
EXPORT unsigned GetFontData(Handle dc, uint32_t tag, uint32_t offset,
                            void *out, unsigned count) {
  Context *d = context(dc);
  if (!d) return UINT32_MAX;
  Object *font = d->selected[FONT];
  if (font && font->face[0]) {
    int matched;
    unsigned size = private_data(font->face, tag, offset, out, count, &matched);
    if (matched) return out && !count && size != UINT32_MAX ? 0 : size;
  }
  if (fixed_object(font)) return wxe_fixed_data(tag, offset, out, count);
  return wxe_font_data(tag, offset, out, count);
}
