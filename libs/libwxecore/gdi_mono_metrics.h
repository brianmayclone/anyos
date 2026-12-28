// SPDX-License-Identifier: MIT
// Convert the installed console font's design units to the Win64 GDI
// outline record. The selected file is the same one exposed by GetFontData.
// Its family and full names include NL (the build without ligatures).

#ifndef WXE_HOST_TEST
static int mono_scale(uint16_t be, int pixels, int units) {
  int value = (int16_t)__builtin_bswap16(be);
  return (int)(((int64_t)value * pixels + (value < 0 ? -units : units) / 2) / units);
}

static int mono_outline(OutlineBody *out, int pixels) {
  uint16_t head[27], os2[45], hhea[10], post[6];
  if (wxe_fixed_data(0x64616568, 0, head, sizeof head) != sizeof head ||
      wxe_fixed_data(0x322f534f, 0, os2, sizeof os2) != sizeof os2 ||
      wxe_fixed_data(0x61656868, 0, hhea, sizeof hhea) != sizeof hhea ||
      wxe_fixed_data(0x74736f70, 0, post, sizeof post) != sizeof post) return 0;
  int units = __builtin_bswap16(head[9]);
  if (!units) return 0;
#define PX(field) mono_scale(field, pixels, units)
  *out = (OutlineBody){
      .selection = __builtin_bswap16(os2[31]), .type = __builtin_bswap16(os2[4]),
      .rise = (int16_t)__builtin_bswap16(hhea[9]), .em = units,
      .ascent = PX(os2[34]), .descent = PX(os2[35]), .gap = PX(os2[36]),
      .cap = PX(os2[44]), .xheight = PX(os2[43]),
      .box = {PX(head[18]), PX(head[21]), PX(head[20]), PX(head[19])},
      .mac_ascent = PX(hhea[2]), .mac_descent = PX(hhea[3]), .mac_gap = PX(hhea[4]),
      .min_ppem = __builtin_bswap16(head[23]),
      .sub_size = {PX(os2[5]), PX(os2[6])}, .sub_offset = {PX(os2[7]), PX(os2[8])},
      .super_size = {PX(os2[9]), PX(os2[10])}, .super_offset = {PX(os2[11]), PX(os2[12])},
      .strike_size = PX(os2[13]), .strike_pos = PX(os2[14]),
      .underline_size = PX(post[5]), .underline_pos = PX(post[4])};
#undef PX
  __builtin_memcpy(out->panose, os2 + 16, sizeof out->panose);
  return 1;
}
#endif
