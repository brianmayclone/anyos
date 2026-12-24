// SPDX-License-Identifier: MIT
// Edges and frame controls of USER32, drawn with the public GDI functions of
// either ABI. The includer defines Handle and Color.
#pragma once

// One line of a border: 1 left, 2 top, 4 right, 8 bottom.
static void edge_line(Handle id, Rect *r, unsigned sides, int light, int dark) {
  if (sides & 1) FillRect(id, &(Rect){r->left, r->top, r->left + 1, r->bottom}, GetSysColorBrush(light));
  if (sides & 2) FillRect(id, &(Rect){r->left, r->top, r->right, r->top + 1}, GetSysColorBrush(light));
  if (sides & 4) FillRect(id, &(Rect){r->right - 1, r->top, r->right, r->bottom}, GetSysColorBrush(dark));
  if (sides & 8) FillRect(id, &(Rect){r->left, r->bottom - 1, r->right, r->bottom}, GetSysColorBrush(dark));
  if (sides & 1) r->left++;
  if (sides & 2) r->top++;
  if (sides & 4) r->right--;
  if (sides & 8) r->bottom--;
}
static int draw_edge(Handle id, Rect *r, unsigned edge, unsigned flags) {
  enum { SHADOW = 16, LIGHT = 20, DARK = 21, FACE = 15, LIGHT3D = 22 };
  if (!r || !context(id)) return 0;
  Rect in = *r;
  int plain = flags & 0xc000; // BF_FLAT, BF_MONO
  int soft = flags & 0x1000;  // BF_SOFT swaps both light shades
  if (edge & 1) edge_line(id, &in, flags & 15, plain ? SHADOW : soft ? LIGHT : LIGHT3D, plain ? SHADOW : DARK);
  else if (edge & 2) edge_line(id, &in, flags & 15, SHADOW, plain ? SHADOW : LIGHT);
  if (edge & 4) edge_line(id, &in, flags & 15, plain ? FACE : soft ? LIGHT3D : LIGHT, plain ? FACE : SHADOW);
  else if (edge & 8) edge_line(id, &in, flags & 15, plain ? FACE : DARK, plain ? FACE : LIGHT3D);
  if (flags & 0x800) FillRect(id, &in, GetSysColorBrush(FACE)); // BF_MIDDLE
  if (flags & 0x2000) *r = in;                                   // BF_ADJUST
  return 1;
}
static int draw_frame_control(Handle id, Rect *r, unsigned type, unsigned state) {
  if (!r || !context(id) || type < 1 || type > 5) return 0;
  Rect in = *r;
  unsigned part = state & 0xff, pushed = state & 0x200;
  int check = type == 4 && part < 0x10, glyph = type != 4;
  Color ink = GetSysColor(state & 0x100 ? 17 : 18); // gray or button text
  if (type == 2) FillRect(id, &in, GetSysColorBrush(4)), ink = GetSysColor(7);
  else if (check) {
    int side = min_i(in.right - in.left, in.bottom - in.top);
    in.left += (in.right - in.left - side) / 2;
    in.top += (in.bottom - in.top - side) / 2;
    in.right = in.left + side;
    in.bottom = in.top + side;
    draw_edge(id, &in, 10, 0x200f);
    FillRect(id, &in, GetSysColorBrush(state & 0x300 ? 15 : 5));
    glyph = (state & 0x400) != 0;
  } else draw_edge(id, &in, pushed ? 10 : 5, 0x280f);
  if (!glyph) {
    if (state & 0x2000) *r = in; // DFCS_ADJUSTRECT
    return 1;
  }
  // A glyph occupies the middle half: check mark, cross, arrow or bar.
  int w = in.right - in.left, h = in.bottom - in.top, u = max_i(min_i(w, h) / 4, 1);
  int cx = in.left + w / 2 + !!pushed, cy = in.top + h / 2 + !!pushed;
  Handle pen = CreatePen(0, max_i(u / 2, 1), ink), brush = CreateSolidBrush(ink);
  Handle old_pen = SelectObject(id, pen), old_brush = SelectObject(id, brush);
  Point pos = {0};
  GetCurrentPositionEx(id, &pos);
  if (check && (part & 4)) Ellipse(id, cx - u, cy - u, cx + u, cy + u);
  else if (check || (type == 2 && part == 1)) {
    Polyline(id, (Point[]){{cx - u, cy}, {cx - u / 3, cy + u}, {cx + u, cy - u}}, 3);
  } else if (type == 1 && part == 0) { // caption close
    Polyline(id, (Point[]){{cx - u, cy - u}, {cx + u, cy + u}}, 2);
    Polyline(id, (Point[]){{cx - u, cy + u}, {cx + u, cy - u}}, 2);
  } else if (type == 1 && part == 1) FillRect(id, &(Rect){cx - u, cy + u - 1, cx + u, cy + u + 1}, brush);
  else if (type == 1) {
    FrameRect(id, &(Rect){cx - u, cy - u, cx + u, cy + u}, brush);
  } else { // scroll arrows: up, down, left, right. A submenu points right.
    unsigned way = type == 2 ? (part & 4 ? 2 : 3) : part & 3;
    int s = way & 1 ? -1 : 1;
    Point a = way < 2 ? (Point){cx, cy - s * u / 2} : (Point){cx - s * u / 2, cy};
    Point b = way < 2 ? (Point){cx - u, cy + s * u / 2} : (Point){cx + s * u / 2, cy - u};
    Point c = way < 2 ? (Point){cx + u, cy + s * u / 2} : (Point){cx + s * u / 2, cy + u};
    Polygon(id, (Point[]){a, b, c}, 3);
  }
  MoveToEx(id, pos.x, pos.y, NULL);
  SelectObject(id, old_pen);
  SelectObject(id, old_brush);
  DeleteObject(pen);
  DeleteObject(brush);
  if (state & 0x2000) *r = in;
  return 1;
}
