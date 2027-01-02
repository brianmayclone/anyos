// SPDX-License-Identifier: MIT
// A negative LOGFONT height specifies the em. A positive height is the
// full cell, with 16 pixels as the default. Inter has no line gap.
static int inter_em(int height) {
  return height < 0 ? -height : ((height ? height : 16) * 2048 + 1239) / 2478;
}
static int font_units(int units, int em) {
  return (units * em + (units < 0 ? -1024 : 1024)) / 2048;
}
