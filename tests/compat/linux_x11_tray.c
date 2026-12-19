// SPDX-License-Identifier: MIT
// cc -O2 -static linux_x11_tray.c -lxcb -lXau -lXdmcp -o xtray
// Exercise a windowless tray client, its balloon, click and icon update.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <xcb/xcb.h>

static xcb_atom_t atom(xcb_connection_t *c, const char *name) {
    xcb_intern_atom_reply_t *r = xcb_intern_atom_reply(c,
        xcb_intern_atom(c, 0, strlen(name), name), NULL);
    if (!r) exit(10);
    xcb_atom_t a = r->atom;
    free(r);
    return a;
}

int main(void) {
    xcb_connection_t *c = xcb_connect(NULL,NULL);
    if (xcb_connection_has_error(c)) return 1;
    xcb_screen_t *s = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
    xcb_get_selection_owner_reply_t *r = xcb_get_selection_owner_reply(c,
        xcb_get_selection_owner(c,atom(c,"_NET_SYSTEM_TRAY_S0")),NULL);
    if (!r || !r->owner) return 2;
    xcb_window_t manager = r->owner, w = xcb_generate_id(c);
    free(r);
    uint32_t attrs[] = {0x10c98b, XCB_EVENT_MASK_BUTTON_PRESS | XCB_EVENT_MASK_BUTTON_RELEASE};
    xcb_create_window(c, s->root_depth, w, s->root, 0,0,16,16,0, XCB_WINDOW_CLASS_INPUT_OUTPUT,
                      s->root_visual, XCB_CW_BACK_PIXEL | XCB_CW_EVENT_MASK, attrs);
    xcb_change_property(c,XCB_PROP_MODE_REPLACE,w,XCB_ATOM_WM_NAME,XCB_ATOM_STRING,8,8,"Tray app");
    xcb_client_message_event_t m = {.response_type=XCB_CLIENT_MESSAGE, .format=32,
        .window=manager, .type=atom(c,"_NET_SYSTEM_TRAY_OPCODE")};
    m.data.data32[2]=w;
    xcb_send_event(c,0,manager,0,(const char *)&m);
    xcb_flush(c);
    xcb_atom_t embed=atom(c,"_XEMBED");
    for (;;) {
        xcb_generic_event_t *e=xcb_wait_for_event(c);
        if (!e) return 3;
        int valid=(e->response_type&127)==XCB_CLIENT_MESSAGE &&
            ((xcb_client_message_event_t *)e)->type==embed;
        free(e);
        if (valid) break;
    }
    puts("LXE_TRAY_EMBEDDED"); fflush(stdout);
    const char body[]="This notification came from a Linux application.";
    m.window=w;
    m.data.data32[1]=1;
    m.data.data32[2]=12000;
    m.data.data32[3]=sizeof(body)-1;
    m.data.data32[4]=42;
    xcb_send_event(c,0,manager,0,(const char *)&m);
    m.type=atom(c,"_NET_SYSTEM_TRAY_MESSAGE_DATA");
    m.format=8;
    for (size_t i=0;i<sizeof(body)-1;i+=20) {
        size_t remain=sizeof(body)-1-i;
        memset(m.data.data8,0,20);
        memcpy(m.data.data8,body+i,remain>20?20:remain);
        xcb_send_event(c,0,manager,0,(const char *)&m);
    }
    xcb_flush(c);
    for (int kind=XCB_BUTTON_PRESS;kind<=XCB_BUTTON_RELEASE;) {
        xcb_generic_event_t *e=xcb_wait_for_event(c);
        if (!e) return 4;
        if ((e->response_type&127)==kind && ((xcb_button_press_event_t *)e)->event==w) kind++;
        free(e);
    }
    uint32_t color=0xff4050;
    xcb_change_window_attributes(c,w,XCB_CW_BACK_PIXEL,&color);
    xcb_clear_area(c,0,w,0,0,16,16);
    xcb_flush(c);
    puts("LXE_TRAY_CLICK_OK"); fflush(stdout);
    sleep(4);
    xcb_destroy_window(c,w);
    xcb_disconnect(c);
    return 0;
}
