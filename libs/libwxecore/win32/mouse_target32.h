// SPDX-License-Identifier: MIT
// The window that receives a native mouse message. PE32 only, included by
// messages.c. The desktop reports the pointer through the top-level window.

int __stdcall IsWindowVisible(u32);
int __stdcall IsWindowEnabled(u32);
// The child at a point on the screen, see sibling_layer.h. Without `any` only
// one with a window procedure. The others take their input from anyUI.
static u32 child_at(u32 parent, const int *point, int any) {
    u32 handles[WINDOWS], hit = 0;
    int layers[WINDOWS], front = INT32_MIN;
    unsigned n = 0;
    enter();
    for (unsigned i = 0; i < WINDOWS; ++i) {
        const Owner *o = owners + i;
        if (o->h && o->tid == me() && o->info.parent == parent && o->info.style & 0x40000000 &&
            (any || o->info.proc) && !(o->info.extended & 0x20)) { // WS_EX_TRANSPARENT
            handles[n] = o->h;
            layers[n++] = o->drawn;
        }
    }
    leave();
    for (unsigned i = 0; i < n; ++i) {
        int r[4];
        if (layers[i] < front || !GetWindowRect(handles[i], r) || point[0] < r[0] || point[1] < r[1] ||
            point[0] >= r[2] || point[1] >= r[3] || !IsWindowVisible(handles[i]) || !IsWindowEnabled(handles[i]) ||
            passes_pointer(handles[i], point, r))
            continue;
        hit = handles[i];
        front = layers[i];
    }
    return hit;
}
static u32 descend(u32 target, const int *point, int any) {
    for (unsigned depth = 0; depth < WINDOWS; ++depth) {
        u32 child = child_at(target, point, any);
        if (!child) break;
        target = child;
    }
    return target;
}
// Posted messages deliberately bypass this. Wheel coordinates are already in
// screen space.
static void target_mouse(uint64_t *event) {
    if (event[1] < 0x200 || event[1] > 0x20e) return;
    u32 target = GetCapture(), root = (u32)event[0];
    int point[] = {(int16_t)event[3], (int16_t)(event[3] >> 16)};
    if (event[1] == 0x20a || event[1] == 0x20e) {
        event[0] = target ? target : descend(root, point, 0); // as in Windows since version 10
        return;
    }
    if (!MapWindowPoints(root, 0, (u32 *)point, 1) && !wxe_own_window(root)) return;
    if (!target) target = descend(root, point, 0);
    if (target == root) return;
    MapWindowPoints(0, target, (u32 *)point, 1);
    event[3] = ((u32)point[0] & 0xffff) | ((u32)point[1] << 16);
    event[0] = target;
}
u32 wxe_child_at(u32 root, const int *point) { return descend(root, point, 1); }
