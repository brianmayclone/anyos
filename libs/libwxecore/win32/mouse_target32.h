// SPDX-License-Identifier: MIT
// The window that receives a native mouse message. PE32 only, included by
// messages.c. The desktop reports the pointer through the top-level window.

int __stdcall IsWindowVisible(u32);
int __stdcall IsWindowEnabled(u32);
// A label lets the pointer through to its parent, unless it has SS_NOTIFY.
static int passes_mouse(const Owner *o) {
    static const u16 label[] = L"static";
    const u16 *name = o->info.builtin_name;
    if (!name) return 0;
    for (int i = 0; i < 7; ++i) {
        u16 c = name[i] >= 'A' && name[i] <= 'Z' ? name[i] + 32 : name[i];
        if (c != label[i]) return 0;
    }
    return !(o->info.style & 0x100);
}
// The child with a window procedure at a point on the screen. Newer windows
// lie on top. Controls without a procedure take their input from anyUI.
static u32 child_at(u32 parent, const int *point) {
    u32 handles[WINDOWS], serial[WINDOWS], newest = 0, hit = 0;
    unsigned n = 0;
    enter();
    for (unsigned i = 0; i < WINDOWS; ++i) {
        const Owner *o = owners + i;
        if (o->h && o->tid == me() && o->info.parent == parent && o->info.style & 0x40000000 &&
            o->info.proc && !(o->info.extended & 0x20) && !passes_mouse(o)) { // WS_EX_TRANSPARENT
            handles[n] = o->h;
            serial[n++] = o->serial;
        }
    }
    leave();
    for (unsigned i = 0; i < n; ++i) {
        int r[4];
        if (serial[i] < newest || !GetWindowRect(handles[i], r) || point[0] < r[0] || point[1] < r[1] ||
            point[0] >= r[2] || point[1] >= r[3] || !IsWindowVisible(handles[i]) || !IsWindowEnabled(handles[i]))
            continue;
        hit = handles[i];
        newest = serial[i];
    }
    return hit;
}
// Posted messages deliberately bypass this. Wheel coordinates are already in
// screen space.
static void target_mouse(uint64_t *event) {
    if (event[1] < 0x200 || event[1] > 0x20e) return;
    u32 target = GetCapture(), root = (u32)event[0];
    if (event[1] == 0x20a || event[1] == 0x20e) {
        if (target) event[0] = target;
        return;
    }
    int point[] = {(int16_t)event[3], (int16_t)(event[3] >> 16)};
    if (!MapWindowPoints(root, 0, (u32 *)point, 1) && !wxe_own_window(root)) return;
    if (!target) {
        target = root;
        for (unsigned depth = 0; depth < WINDOWS; ++depth) {
            u32 child = child_at(target, point);
            if (!child) break;
            target = child;
        }
    }
    if (target == root) return;
    MapWindowPoints(0, target, (u32 *)point, 1);
    event[3] = ((u32)point[0] & 0xffff) | ((u32)point[1] << 16);
    event[0] = target;
}
