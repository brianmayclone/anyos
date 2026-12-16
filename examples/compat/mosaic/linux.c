// SPDX-License-Identifier: MIT
#include "editor.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <xcb/xcb.h>

static int save_bitmap(void) {
  FILE *f = fopen("/tmp/mosaic.bmp", "wb");
  if (!f)
    return 0;
  encode();
  size_t written = fwrite(bitmap, 1, sizeof bitmap, f);
  return fclose(f) == 0 && written == sizeof bitmap;
}

int main(void) {
  xcb_connection_t *c = xcb_connect(NULL, NULL);
  if (xcb_connection_has_error(c))
    return 10;
  xcb_screen_t *s = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
  if (s->root_depth != 24)
    return 11;
  xcb_window_t w = xcb_generate_id(c);
  xcb_gcontext_t gc = xcb_generate_id(c);
  uint32_t mask = XCB_EVENT_MASK_EXPOSURE | XCB_EVENT_MASK_KEY_PRESS |
                  XCB_EVENT_MASK_BUTTON_PRESS | XCB_EVENT_MASK_BUTTON_RELEASE |
                  XCB_EVENT_MASK_BUTTON_1_MOTION;
  xcb_create_window(c, 24, w, s->root, 0, 0, W, H, 0,
                    XCB_WINDOW_CLASS_INPUT_OUTPUT, s->root_visual,
                    XCB_CW_EVENT_MASK, &mask);
  const char *title = "Mosaic Studio  /  Linux";
  xcb_change_property(c, XCB_PROP_MODE_REPLACE, w, XCB_ATOM_WM_NAME,
                      XCB_ATOM_STRING, 8, strlen(title), title);
  xcb_create_gc(c, gc, w, 0, NULL);
  xcb_map_window(c, w);
  xcb_flush(c);
  landscape();
  static const char keys[256] = {
      [9] = 27,   [24] = 'Q', [33] = 'P', [38] = 'A', [39] = 'S',
      [41] = 'F', [42] = 'G', [46] = 'L', [56] = 'B', [26] = 'E',
      [30] = 'U', [54] = 'C', [65] = ' '};
  for (;;) {
    xcb_generic_event_t *ev = xcb_wait_for_event(c);
    if (!ev)
      return 12;
    int kind = ev->response_type & 127;
    int redraw = 1, quit = 0;
    switch (kind) {
    case XCB_EXPOSE:
      break;
    case XCB_KEY_PRESS: {
      int k = keys[((xcb_key_press_event_t *)ev)->detail];
      if (k == 27 || k == 'Q')
        quit = 1;
      else
        key(k);
      break;
    }
    case XCB_BUTTON_PRESS:
    case XCB_MOTION_NOTIFY: {
      xcb_button_press_event_t *b = (void *)ev;
      pointer(b->event_x, b->event_y, kind == XCB_BUTTON_PRESS);
      break;
    }
    case XCB_BUTTON_RELEASE:
      dragging = 0;
      redraw = 0;
      break;
    default:
      redraw = 0;
    }
    free(ev);
    if (quit)
      break;
    if (!redraw)
      continue;
    render();
    for (int y = 0; y < H; y += 64) {
      int rows = H - y > 64 ? 64 : H - y;
      xcb_put_image(c, XCB_IMAGE_FORMAT_Z_PIXMAP, w, gc, W, rows, 0, y, 0, 24,
                    rows * W * 4, (const unsigned char *)frame[y]);
    }
    xcb_flush(c);
  }
  xcb_free_gc(c, gc);
  xcb_destroy_window(c, w);
  xcb_flush(c);
  xcb_disconnect(c);
  puts("MOSAIC_EXIT");
  return 0;
}
