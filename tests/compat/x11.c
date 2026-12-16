// A small unmodified-ABI Linux XCB application. All drawing uses core X11.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <xcb/xcb.h>

static void fill(xcb_connection_t *c, xcb_window_t w, xcb_gcontext_t gc, int x,
                 int y, int width, int height, uint32_t color) {
  xcb_rectangle_t box = {x, y, width, height};
  xcb_change_gc(c, gc, XCB_GC_FOREGROUND, &color);
  xcb_poly_fill_rectangle(c, w, gc, 1, &box);
}

int main(void) {
  int screen = 0;
  xcb_connection_t *c = xcb_connect(NULL, &screen);
  if (xcb_connection_has_error(c))
    return 10;
  xcb_screen_t *s = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
  xcb_window_t w = xcb_generate_id(c);
  xcb_gcontext_t gc = xcb_generate_id(c);
  uint32_t attrs[] = {0x12213a, XCB_EVENT_MASK_EXPOSURE |
                                    XCB_EVENT_MASK_KEY_PRESS |
                                    XCB_EVENT_MASK_BUTTON_PRESS};
  xcb_create_window(c, s->root_depth, w, s->root, 0, 0, 432, 232, 0,
                    XCB_WINDOW_CLASS_INPUT_OUTPUT, s->root_visual,
                    XCB_CW_BACK_PIXEL | XCB_CW_EVENT_MASK, attrs);
  const char *name = "Linux  /  XCB";
  xcb_change_property(c, XCB_PROP_MODE_REPLACE, w, XCB_ATOM_WM_NAME,
                      XCB_ATOM_STRING, 8, strlen(name), name);
  uint32_t colors[] = {0xffffff, attrs[0]};
  xcb_create_gc(c, gc, w, XCB_GC_FOREGROUND | XCB_GC_BACKGROUND, colors);
  xcb_map_window(c, w);
  xcb_flush(c);
  int input = 0;
  for (;;) {
    xcb_generic_event_t *ev = xcb_wait_for_event(c);
    if (!ev)
      return 11;
    int kind = ev->response_type & 0x7f;
    free(ev);
    if (kind == XCB_KEY_PRESS || kind == XCB_BUTTON_PRESS) {
      if (++input == 2)
        break;
    } else if (kind != XCB_EXPOSE)
      return 12;
    fill(c, w, gc, 0, 0, 432, 232, attrs[0]);
    uint32_t ink = 0xf1f6ff;
    int bars[] = {24, 48, 36, 68, 51, 80, 57, 75, 96, 93, 73, 110};
    for (int i = 0; i < 12; ++i) {
      int height = bars[input ? 11 - i : i];
      fill(c, w, gc, 24 + i * 32, 164 - height, 22, height,
           input ? 0x55dec6 : 0x649cff);
    }
    xcb_change_gc(c, gc, XCB_GC_FOREGROUND, &ink);
    const char *text = input ? "Input received. Press a key to exit."
                             : "Press any key or click to reverse the chart.";
    xcb_image_text_8(c, 18, w, gc, 24, 32, "Debian  /  x86_64 ");
    xcb_image_text_8(c, strlen(text), w, gc, 24, 205, text);
    xcb_flush(c);
  }
  xcb_free_gc(c, gc);
  xcb_destroy_window(c, w);
  xcb_flush(c);
  xcb_disconnect(c);
  puts("XCB_OK");
  return 0;
}
