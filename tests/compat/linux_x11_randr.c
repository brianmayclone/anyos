// SPDX-License-Identifier: MIT
// Exercise the actual Xlib extension decoder and LXE's X11 TCP transport.
#include <X11/Xlib.h>
#include <X11/extensions/Xrandr.h>
#include <stdio.h>
#include <string.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "RandR failed at %d\n", __LINE__); return 1; } } while (0)

int main(void) {
    Display *d = XOpenDisplay(NULL);
    CHECK(d);
    int event, error, major, minor;
    CHECK(XRRQueryExtension(d, &event, &error) && event && error);
    CHECK(XRRQueryVersion(d, &major, &minor) && (major > 1 || (major == 1 && minor >= 3)));
    int screen = DefaultScreen(d);
    Window root = RootWindow(d, screen);
    int w = DisplayWidth(d, screen), h = DisplayHeight(d, screen);
    int left, top, right, bottom;
    CHECK(XRRGetScreenSizeRange(d, root, &left, &top, &right, &bottom));
    CHECK(w >= left && w <= right && h >= top && h <= bottom);
    XRRSelectInput(d, root, RRScreenChangeNotifyMask | RROutputChangeNotifyMask | RRCrtcChangeNotifyMask);
    XRRScreenConfiguration *cfg = XRRGetScreenInfo(d, root);
    CHECK(cfg);
    int n = 0;
    XRRScreenSize *sizes = XRRConfigSizes(cfg, &n);
    CHECK(n == 1 && sizes && sizes[0].width == w && sizes[0].height == h);
    CHECK(sizes[0].mwidth == DisplayWidthMM(d, screen) && sizes[0].mheight == DisplayHeightMM(d, screen));
    XRRFreeScreenConfigInfo(cfg);
    for (int current = 0; current < 2; ++current) {
        XRRScreenResources *r = current ? XRRGetScreenResourcesCurrent(d, root) : XRRGetScreenResources(d, root);
        CHECK(r && r->noutput == 1 && r->ncrtc == 1 && r->nmode == 1);
        CHECK(XRRGetOutputPrimary(d, root) == r->outputs[0]);
        XRROutputInfo *o = XRRGetOutputInfo(d, r, r->outputs[0]);
        CHECK(o && o->connection == RR_Connected && o->nameLen && o->crtc == r->crtcs[0]);
        CHECK(o->ncrtc == 1 && o->crtcs[0] == o->crtc && o->npreferred == 1);
        CHECK(o->nmode == 1 && o->modes[0] == r->modes[0].id);
        XRRCrtcInfo *c = XRRGetCrtcInfo(d, r, o->crtc);
        CHECK(c && c->noutput == 1 && c->outputs[0] == r->outputs[0]);
        CHECK(c->mode == o->modes[0] && c->rotation == RR_Rotate_0);
        CHECK(c->width == (unsigned)w && c->height == (unsigned)h);
        CHECK(r->modes[0].width == c->width && r->modes[0].height == c->height);
        char mode[32];
        snprintf(mode, sizeof(mode), "%dx%d", w, h);
        CHECK(r->modes[0].nameLength == strlen(mode) && !strcmp(r->modes[0].name, mode));
        XRRFreeCrtcInfo(c);
        XRRFreeOutputInfo(o);
        XRRFreeScreenResources(r);
    }
    XRRSelectInput(d, root, 0);
    XSync(d, False);
    XCloseDisplay(d);
    printf("LXE_RANDR_OK %dx%d\n", w, h);
    return 0;
}
