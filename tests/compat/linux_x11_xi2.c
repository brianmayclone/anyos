// SPDX-License-Identifier: MIT
// Exercise XI2 using the real Xlib and libXi wire decoders.
#include <X11/Xlib.h>
#include <X11/extensions/XInput.h>
#include <X11/extensions/XInput2.h>
#include <stdio.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "XI2 failed at %d: %s\n", __LINE__, #x); return 1; } } while (0)

int main(void) {
    Display *d = XOpenDisplay(NULL);
    CHECK(d);
    int op, event, error;
    CHECK(XQueryExtension(d, "XInputExtension", &op, &event, &error));
    // AWT asks for the core pointer through XI1 before negotiating XI2.
    int n = 0, legacy_buttons = 0, legacy_keys = 0;
    XDeviceInfo *list = XListInputDevices(d, &n);
    CHECK(list && n >= 2);
    for (int i = 0; i < n; ++i) {
        CHECK(list[i].name && *list[i].name);
        XAnyClassPtr cls = list[i].inputclassinfo;
        for (int j = 0; j < list[i].num_classes; ++j) {
            CHECK(cls && cls->length > 0);
            if (list[i].use == IsXPointer && cls->class == ButtonClass)
                legacy_buttons = ((XButtonInfo *)cls)->num_buttons;
            if (list[i].use == IsXKeyboard && cls->class == KeyClass)
                legacy_keys = ((XKeyInfo *)cls)->num_keys;
            cls = (XAnyClassPtr)((char *)cls + cls->length);
        }
    }
    XFreeDeviceList(list);
    CHECK(legacy_buttons >= 3 && legacy_keys >= 100);
    int major = 2, minor = 0;
    CHECK(XIQueryVersion(d, &major, &minor) == Success && major == 2);
    int count = 0, pointer = -1, keyboard = -1, buttons = 0, keys = 0;
    XIDeviceInfo *devices = XIQueryDevice(d, XIAllMasterDevices, &count);
    CHECK(devices && count >= 2);
    for (int i = 0; i < count; ++i) {
        const XIDeviceInfo *dev = &devices[i];
        if (dev->use == XIMasterPointer) {
            pointer = dev->deviceid;
            keyboard = dev->attachment;
            for (int j = 0; j < dev->num_classes; ++j) {
                if (dev->classes[j]->type == XIButtonClass)
                    buttons = ((XIButtonClassInfo *)dev->classes[j])->num_buttons;
            }
        }
        if (dev->use == XIMasterKeyboard) {
            for (int j = 0; j < dev->num_classes; ++j) {
                if (dev->classes[j]->type == XIKeyClass)
                    keys = ((XIKeyClassInfo *)dev->classes[j])->num_keycodes;
            }
        }
    }
    CHECK(pointer >= 2 && keyboard >= 2 && buttons >= 3 && keys >= 100);
    XIFreeDeviceInfo(devices);
    Window root = DefaultRootWindow(d);
    Window w = XCreateSimpleWindow(d, root, 20, 40, 100, 100, 0, 0, 0);
    unsigned char bits[4] = {0};
    XISetMask(bits, XI_KeyPress);
    XISetMask(bits, XI_ButtonPress);
    XIEventMask mask = { XIAllMasterDevices, sizeof bits, bits };
    CHECK(XISelectEvents(d, w, &mask, 1) == Success);
    XIEventMask *readback = XIGetSelectedEvents(d, w, &count);
    CHECK(readback && count == 1 && readback->deviceid == mask.deviceid &&
          readback->mask_len > 0 && readback->mask[0] == bits[0]);
    XFree(readback);
    Window ret_root, child;
    double x, y, wx, wy;
    XIButtonState state = {0};
    XIModifierState mods;
    XIGroupState group;
    CHECK(XIQueryPointer(d, pointer, w, &ret_root, &child, &x, &y, &wx, &wy, &state, &mods, &group));
    CHECK(ret_root == root && x - wx == 20 && y - wy == 40);
    XFree(state.mask);
    XDestroyWindow(d, w);
    XCloseDisplay(d);
    puts("linux_x11_xi2 OK");
    return 0;
}
