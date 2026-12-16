// SPDX-License-Identifier: MIT
// Shared editor, independent of both window systems. A 96x52 indexed canvas.
#ifndef MOSAIC_EDITOR_H
#define MOSAIC_EDITOR_H
typedef unsigned int Color;
enum { W = 800, H = 552, COLS = 96, ROWS = 52, SCALE = 8, LEFT = 16, TOP = 68 };
enum { PEN, LINE, BOX, FILL, ERASE, UNDO, CLEAR, SAVE };
static Color frame[H][W];
static unsigned char art[ROWS][COLS], previous[ROWS][COLS];
static unsigned tool, ink = 7, saved, dragging, grid, undoable;
static int anchor_x, anchor_y;
static const Color palette[] = {
    0x14182f, 0x27274c, 0x493c79, 0x8658a3, 0xbf679d, 0xe88186,
    0xffaa79, 0xffd485, 0xfff0bc, 0xf3f6ff, 0x77decb, 0x35afa9,
    0x226f8c, 0x184065, 0x597cf7, 0xabbbff, 0xf35362, 0xff8292,
};
static const char *names[] = {"PEN",   "LINE", "BOX",   "FILL",
                              "ERASE", "UNDO", "CLEAR", "SAVE"};
// Five columns per glyph, seven bits from top to bottom.
static const unsigned char glyphs[][5] = {
    {126, 9, 9, 9, 126},   {127, 73, 73, 73, 54},  {62, 65, 65, 65, 34},
    {127, 65, 65, 34, 28}, {127, 73, 73, 73, 65},  {127, 9, 9, 9, 1},
    {62, 65, 73, 73, 122}, {127, 8, 8, 8, 127},    {65, 65, 127, 65, 65},
    {32, 64, 65, 63, 1},   {127, 8, 20, 34, 65},   {127, 64, 64, 64, 64},
    {127, 2, 12, 2, 127},  {127, 2, 4, 8, 127},    {62, 65, 65, 65, 62},
    {127, 9, 9, 9, 6},     {62, 65, 81, 33, 94},   {127, 9, 25, 41, 70},
    {38, 73, 73, 73, 50},  {1, 1, 127, 1, 1},      {63, 64, 64, 64, 63},
    {31, 32, 64, 32, 31},  {127, 32, 24, 32, 127}, {99, 20, 8, 20, 99},
    {3, 4, 120, 4, 3},     {97, 81, 73, 69, 67}};
static int save_bitmap(void);
static int abs_i(int i) { return i < 0 ? -i : i; }
static void rect(int x, int y, int w, int h, Color c) {
  for (int j = y; j < y + h; ++j)
    for (int i = x; i < x + w; ++i)
      frame[j][i] = c;
}
static void label(int x, int y, const char *s, Color color) {
  while (*s) {
    if (*s >= 'A' && *s <= 'Z')
      for (int i = 0; i < 5; i++)
        for (int j = 0; j < 7; j++)
          if (glyphs[*s - 'A'][i] & (1 << j))
            rect(x + i * 2, y + j * 2, 2, 2, color);
    x += 12;
    ++s;
  }
}
static void landscape(void) {
  // Layered ridgelines, sun and reflected light in a small palette.
  for (int y = 0; y < ROWS; y++)
    for (int x = 0; x < COLS; x++) {
      int dx = x - 63, dy = y - 18;
      int c = 2 + y / 5;
      if ((x * 109 + y * 37 + x * y) % 137 == 0 && y < 12)
        c = 9;
      if (dx * dx + dy * dy <= 94)
        c = 8;
      if (y >= 17 + abs_i(x % 32 - 16) * 2 / 3 + (x * 19 % 3))
        c = 4;
      if (y >= 23 + abs_i((x + 9) % 29 - 14) / 2 + (x * 7 % 3))
        c = 3;
      if (y >= 27 + abs_i((x + 14) % 44 - 22) / 3)
        c = 2;
      if (y >= 33) {
        c = y < 38 ? 4 : y < 46 ? 3 : 2;
        if (abs_i(dx) < (53 - y) / 2 + (x * 3 + y * 17) % 6 &&
            (x + y * 7) % 11 > 1)
          c = (y % 3 == 0) ? 7 : 6;
        if ((y * x + 17 * x + y) % 59 < 2)
          c = 5;
      }
      if (y >= 35 + x / 4 + (x * 5 % 3) || y >= 38 + (96 - x) / 2)
        c = 1;
      if (y >= 40 + x / 5 || y >= 44 + (96 - x) / 2)
        c = 0;
      art[y][x] = c;
    }
  for (int t = 0; t < 7; t++) {
    int x = 4 + t * 4, y = 12 + (t * 7 % 11) + t * 2;
    for (int j = y; j < ROWS; j++) {
      int r = (j - y) / 5;
      if (r > 4)
        r = 4;
      if ((j - y) % 4 == 0 && r)
        r--;
      for (int i = -r; i <= r; i++)
        art[j][x + i] = 0;
    }
  }
}
static void render(void) {
  rect(0, 0, W, H, 0x141720);
  rect(0, 0, W, 54, 0x222736);
  for (int i = 0; i < 8; i++) {
    int x = 16 + i * 98, len = 0;
    while (names[i][len])
      len++;
    rect(x, 10, 89, 34, i == (int)tool ? 0x475fda : 0x31384b);
    label(x + 45 - len * 6, 20, names[i], 0xf3f5ff);
  }
  for (int y = 0; y < ROWS; y++)
    for (int x = 0; x < COLS; x++)
      rect(LEFT + x * SCALE, TOP + y * SCALE, SCALE - grid, SCALE - grid,
           palette[art[y][x]]);
  for (int i = 0; i < 18; i++) {
    int x = 17 + i * 32;
    if (i == (int)ink)
      rect(x - 3, 503, 30, 36, 0xffffff);
    rect(x, 506, 24, 30, palette[i]);
  }
  label(624, 514,
        saved == 1   ? "BMP SAVED"
        : saved == 2 ? "SAVE FAILED"
        : grid       ? "GRID ON"
                     : "MOSAIC",
        0xaab8d5);
}
static void checkpoint(void) {
  for (int y = 0; y < ROWS; y++)
    for (int x = 0; x < COLS; x++)
      previous[y][x] = art[y][x];
  undoable = 1;
  saved = 0;
}
static void action(unsigned id) {
  dragging = 0;
  saved = 0;
  if (id < UNDO)
    tool = id;
  if (id == UNDO && undoable) {
    for (int y = 0; y < ROWS; y++)
      for (int x = 0; x < COLS; x++) {
        unsigned char c = previous[y][x];
        previous[y][x] = art[y][x];
        art[y][x] = c;
      }
  }
  if (id == CLEAR) {
    checkpoint();
    for (int y = 0; y < ROWS; y++)
      for (int x = 0; x < COLS; x++)
        art[y][x] = 9;
  }
  if (id == SAVE)
    saved = save_bitmap() ? 1 : 2;
}
static void key(int k) {
  const char *keys = "PLBFEUCS";
  for (unsigned i = 0; keys[i]; i++)
    if (k == keys[i])
      action(i);
  if (k == 'G')
    grid = !grid;
  if (k == ' ')
    ink = (ink + 1) % 18;
}
static void flood(int x, int y) {
  static unsigned short stack[ROWS * COLS];
  unsigned n = 0, from = art[y][x];
  if (from == ink)
    return;
  stack[n++] = y * COLS + x;
  art[y][x] = ink;
  while (n) {
    unsigned cell = stack[--n];
    x = cell % COLS;
    y = cell / COLS;
    for (int i = 0; i < 4; i++) {
      int a = x + (i == 0) - (i == 1), b = y + (i == 2) - (i == 3);
      if (a >= 0 && a < COLS && b >= 0 && b < ROWS && art[b][a] == from) {
        art[b][a] = ink;
        stack[n++] = b * COLS + a;
      }
    }
  }
}
static void pointer(int x, int y, int down) {
  if (down && y >= 10 && y < 44 && x >= 16 && x < 800) {
    action((x - 16) / 98);
    return;
  }
  if (down && y >= 502 && y < 540 && x >= 16 && x < 592) {
    ink = (x - 16) / 32;
    return;
  }
  if (x < LEFT || x >= LEFT + SCALE * COLS || y < TOP ||
      y >= TOP + SCALE * ROWS)
    return;
  x = (x - LEFT) / SCALE;
  y = (y - TOP) / SCALE;
  if (down) {
    checkpoint();
    if (tool == FILL) {
      flood(x, y);
      return;
    }
    dragging = 1;
    anchor_x = x;
    anchor_y = y;
  }
  if (!dragging)
    return;
  if (tool == LINE || tool == BOX) {
    for (int j = 0; j < ROWS; j++)
      for (int i = 0; i < COLS; i++)
        art[j][i] = previous[j][i];
  }
  int dx = x - anchor_x, dy = y - anchor_y;
  int steps = abs_i(dx) > abs_i(dy) ? abs_i(dx) : abs_i(dy);
  if (steps == 0)
    steps = 1;
  for (int i = 0; i <= steps; i++) {
    int a = anchor_x + dx * i / steps, b = anchor_y + dy * i / steps;
    if (tool == BOX) {
      art[y][a] = art[anchor_y][a] = ink;
      art[b][x] = art[b][anchor_x] = ink;
    } else
      art[b][a] = tool == ERASE ? 9 : ink;
  }
  if (tool == PEN || tool == ERASE) {
    anchor_x = x;
    anchor_y = y;
  }
}
// Little-endian uncompressed 32-bit BMP. Store the artwork, without chrome.
static unsigned char bitmap[54 + ROWS * COLS * 4];
static void put32(int offset, unsigned n) {
  for (int i = 0; i < 4; i++)
    bitmap[offset + i] = (unsigned char)(n >> (8 * i));
}
static void encode(void) {
  bitmap[0] = 'B';
  bitmap[1] = 'M';
  put32(2, sizeof bitmap);
  put32(10, 54);
  put32(14, 40);
  put32(18, COLS);
  put32(22, ROWS);
  put32(26, 0x200001);
  put32(34, sizeof bitmap - 54);
  for (int y = 0; y < ROWS; y++)
    for (int x = 0; x < COLS; x++)
      put32(54 + (y * COLS + x) * 4,
            0xff000000 | palette[art[ROWS - 1 - y][x]]);
}
#endif
