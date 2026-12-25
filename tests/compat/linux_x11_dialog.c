// Build with cc -static linux_x11_dialog.c -lxcb -lXau -lXdmcp.
// A red main window with a blue dialog. Every click is reported, so the
// desktop test can tell which of the two windows received it. With an argument
// the dialog opens first, as in VLC, and the main window two seconds later.
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <xcb/xcb.h>

static xcb_connection_t *c;

static xcb_window_t window(xcb_screen_t *s, int w, int h, uint32_t color, xcb_window_t owner) {
    xcb_window_t id = xcb_generate_id(c);
    uint32_t values[] = {color, XCB_EVENT_MASK_BUTTON_PRESS | XCB_EVENT_MASK_KEY_PRESS};
    xcb_create_window(c, XCB_COPY_FROM_PARENT, id, s->root, 0, 0, w, h, 0,
                      XCB_WINDOW_CLASS_INPUT_OUTPUT, s->root_visual,
                      XCB_CW_BACK_PIXEL | XCB_CW_EVENT_MASK, values);
    if (owner)
        xcb_change_property(c, XCB_PROP_MODE_REPLACE, id, XCB_ATOM_WM_TRANSIENT_FOR,
                            XCB_ATOM_WINDOW, 32, 1, &owner);
    return id;
}

int main(int argc, char **argv) {
    int dialog_first = argc > 1;
    setbuf(stdout, NULL);
    c = xcb_connect(NULL, NULL);
    if (xcb_connection_has_error(c)) return 1;
    xcb_screen_t *s = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
    xcb_window_t owner = window(s, 600, 400, 0xff0000, 0);
    xcb_window_t dialog = window(s, 240, 160, 0x0000ff, owner);
    (void)argv;
    xcb_map_window(c, dialog_first ? dialog : owner);
    xcb_flush(c);
    sleep(2);
    xcb_map_window(c, dialog_first ? owner : dialog);
    xcb_flush(c);
    puts("DIALOG-READY");
    xcb_generic_event_t *e;
    while ((e = xcb_wait_for_event(c))) {
        if ((e->response_type & 127) == XCB_BUTTON_PRESS)
            puts(((xcb_button_press_event_t *)e)->event == dialog ? "CLICK-DIALOG" : "CLICK-MAIN");
        if ((e->response_type & 127) == XCB_KEY_PRESS)
            puts(((xcb_key_press_event_t *)e)->event == dialog ? "KEY-DIALOG" : "KEY-MAIN");
        free(e);
    }
    return 0;
}
