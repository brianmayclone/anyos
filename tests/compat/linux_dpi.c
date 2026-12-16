// SPDX-License-Identifier: MIT
// Real XCB connection. The alternating columns must survive presentation.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <xcb/xcb.h>

static xcb_atom_t atom(xcb_connection_t *c, const char *name) {
  xcb_intern_atom_reply_t *r = xcb_intern_atom_reply(
      c, xcb_intern_atom(c, 1, strlen(name), name), NULL);
  xcb_atom_t v = r ? r->atom : 0;
  free(r);
  return v;
}

static int live(xcb_connection_t *c, xcb_window_t root, xcb_atom_t settings,
                int dpi) {
  int mask = 0;
  for (int i = 0; i < 600 && mask != 3; i++) {
    xcb_generic_event_t *event = xcb_poll_for_event(c);
    if (!event) {
      usleep(50000);
      continue;
    }
    if ((event->response_type & 0x7f) == XCB_PROPERTY_NOTIFY) {
      xcb_property_notify_event_t *p = (void *)event;
      if (p->window == root && p->state == XCB_PROPERTY_NEW_VALUE) {
        if (p->atom == XCB_ATOM_RESOURCE_MANAGER)
          mask |= 1;
        if (p->atom == settings)
          mask |= 2;
      }
    }
    free(event);
  }
  if (mask != 3)
    return 17;
  xcb_get_property_reply_t *r = xcb_get_property_reply(
      c, xcb_get_property(c, 0, root, settings, settings, 0, 128), NULL);
  if (!r || r->format != 8 || xcb_get_property_value_length(r) < 32)
    return 18;
  int xft;
  memcpy(&xft, (unsigned char *)xcb_get_property_value(r) + 28, sizeof(xft));
  free(r);
  if (xft != dpi * 1024)
    return 19;
  printf("LXE_DPI_LIVE_OK %d dpi\n", dpi);
  fflush(stdout);
  return 0;
}

int main(int argc, char **argv) {
  xcb_connection_t *c = xcb_connect(NULL, NULL);
  if (xcb_connection_has_error(c))
    return 10;
  xcb_screen_t *s = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
  if (s->width_in_pixels != SCREEN_W || s->height_in_pixels != SCREEN_H ||
      s->width_in_millimeters != (SCREEN_W * 254 + DPI * 5) / (DPI * 10) ||
      s->height_in_millimeters != (SCREEN_H * 254 + DPI * 5) / (DPI * 10))
    return 11;
  xcb_get_geometry_reply_t *g =
      xcb_get_geometry_reply(c, xcb_get_geometry(c, s->root), NULL);
  if (!g || g->width != SCREEN_W || g->height != SCREEN_H)
    return 12;
  free(g);
  xcb_get_property_reply_t *r = xcb_get_property_reply(
      c, xcb_get_property(c, 0, s->root, XCB_ATOM_RESOURCE_MANAGER,
                          XCB_ATOM_STRING, 0, 128), NULL);
  char expected[32];
  int len = snprintf(expected, sizeof(expected), "Xft.dpi:\t%d\n", DPI);
  if (!r || r->format != 8 || xcb_get_property_value_length(r) != len ||
      memcmp(xcb_get_property_value(r), expected, len))
    return 13;
  free(r);
  xcb_atom_t property = atom(c, "_XSETTINGS_SETTINGS");
  xcb_get_selection_owner_reply_t *owner = xcb_get_selection_owner_reply(
      c, xcb_get_selection_owner(c, atom(c, "_XSETTINGS_S0")), NULL);
  if (!property || !owner || !owner->owner)
    return 14;
  r = xcb_get_property_reply(c, xcb_get_property(c, 0, owner->owner, property,
                                                 property, 0, 128), NULL);
  free(owner);
  if (!r || r->format != 8 || xcb_get_property_value_length(r) < 32)
    return 15;
  unsigned char *p = xcb_get_property_value(r);
  int xft;
  memcpy(&xft, p + 28, sizeof(xft));
  if (memcmp(p + 16, "Xft/DPI", 7) || xft != 1024 * DPI)
    return 16;
  free(r);

  xcb_window_t w = xcb_generate_id(c);
  xcb_gcontext_t gc = xcb_generate_id(c);
  if (argc == 2) {
    uint32_t events = XCB_EVENT_MASK_PROPERTY_CHANGE;
    xcb_change_window_attributes(c, s->root, XCB_CW_EVENT_MASK, &events);
  }
  uint32_t bg = 0xff0000, fg = 0x00ff00;
  xcb_create_window(c, s->root_depth, w, s->root, 0, 0, 480, 240, 0,
                    XCB_WINDOW_CLASS_INPUT_OUTPUT, s->root_visual,
                    XCB_CW_BACK_PIXEL, &bg);
  xcb_create_gc(c, gc, w, XCB_GC_FOREGROUND, &fg);
  xcb_map_window(c, w);
  xcb_rectangle_t stripes[240];
  for (int i = 0; i < 240; ++i)
    stripes[i] = (xcb_rectangle_t){i * 2, 0, 1, 240};
  xcb_poly_fill_rectangle(c, w, gc, 240, stripes);
  xcb_flush(c);
  printf("LXE_DPI_OK %dx%d %d dpi\n", SCREEN_W, SCREEN_H, DPI);
  fflush(stdout);
  if (argc == 2) {
    int status = live(c, s->root, property, atoi(argv[1]));
    if (status)
      return status;
  }
  sleep(4);
  xcb_destroy_window(c, w);
  xcb_flush(c);
  xcb_disconnect(c);
  return 0;
}
