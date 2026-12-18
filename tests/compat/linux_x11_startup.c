// SPDX-License-Identifier: MIT
// A launcher may exit in the console, or finish installing an application
// before opening X11 for the first time.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <xcb/xcb.h>

static int connect_and_sync(void) {
    xcb_connection_t *c = xcb_connect(NULL, NULL);
    if (!c || xcb_connection_has_error(c))
        return 2;
    xcb_get_input_focus_reply_t *r =
        xcb_get_input_focus_reply(c, xcb_get_input_focus(c), NULL);
    int status = r ? 0 : 3;
    free(r);
    xcb_disconnect(c);
    return status;
}

int main(int argc, char **argv) {
    if (argc != 2 || !getenv("DISPLAY"))
        return 4;
    if (!strcmp(argv[1], "success"))
        return 0;
    if (!strcmp(argv[1], "restart"))
        return 42;
    if (!strcmp(argv[1], "delay")) {
        struct timespec start, end;
        if (clock_gettime(CLOCK_MONOTONIC, &start) || sleep(122) ||
            clock_gettime(CLOCK_MONOTONIC, &end) || end.tv_sec - start.tv_sec <= 120)
            return 5;
    } else if (strcmp(argv[1], "probe")) {
        return 6;
    }
    int status = connect_and_sync();
    if (status)
        return status;
    // A display probe can disconnect without ever mapping a window.
    usleep(300000);
    status = connect_and_sync();
    if (!status)
        puts("LXE_X11_STARTUP_OK");
    return status;
}
