// SPDX-License-Identifier: MIT
#include "scene.h"
#include "draw.h"
#include "target.h"
#include "../d3d11/window_pixels.h"

__declspec(dllimport) void Sleep(unsigned);

static unsigned comp_locked;
Scene *comp_scenes;
void comp_lock(void) {
    while (__atomic_exchange_n(&comp_locked, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
void comp_unlock(void) { __atomic_store_n(&comp_locked, 0, __ATOMIC_RELEASE); }

static int scene_resize(Scene *s, int w, int h) {
    if (s->store && s->width == w && s->height == h) return 1;
    size_t n = (size_t)w * h;
    uint32_t *store = HeapAlloc(GetProcessHeap(), 8, n * 8);
    if (!store) return 0;
    if (s->store) HeapFree(GetProcessHeap(), 0, s->store);
    s->store = s->under = store;
    s->shown = store + n;
    s->width = w;
    s->height = h;
    return 1;
}
// Called with the composition lock held.
void compose_scene(Scene *s) {
    uintptr_t dc = WxeGetSurface(s->window);
    if (dc) wxe_dc_fit(dc);
    void *token = dc ? wxe_begin_present(dc) : NULL;
    int w, h, pitch;
    uint32_t *to = token ? wxe_dc_pixels(dc, &w, &h, &pitch) : NULL;
    if (to && w > 0 && h > 0 && scene_resize(s, w, h)) {
        // Whatever differs from the last frame was drawn by GDI since.
        for (int y = 0; y < h; ++y) {
            const uint32_t *row = to + (ptrdiff_t)y * pitch;
            uint32_t *under = s->under + (size_t)y * w, *shown = s->shown + (size_t)y * w;
            for (int x = 0; x < w; ++x) {
                if (row[x] != shown[x]) under[x] = s->clear ? 0 : row[x];
                shown[x] = under[x];
            }
        }
        for (int i = 0; i < 2; ++i)
            if (s->targets[i] && s->targets[i]->live)
                draw_tree(s->targets[i]->live, s->shown, w, h);
        for (int y = 0; y < h; ++y)
            __builtin_memcpy(to + (ptrdiff_t)y * pitch, s->shown + (size_t)y * w, (size_t)w * 4);
        wxe_dc_dirty(dc);
        wxe_dc_present(dc);
    }
    wxe_end_present(token);
}
static int shows(const Visual *v, const Swap *swap) {
    if (v->live.content == &swap->base) return 1;
    for (unsigned i = 0; i < v->live.count; ++i)
        if (shows(v->live.children[i], swap)) return 1;
    return 0;
}
void compose_swap(Swap *swap) {
    for (Scene *s = comp_scenes; s; s = s->next)
        for (int i = 0; i < 2; ++i)
            if (s->targets[i] && s->targets[i]->live && shows(s->targets[i]->live, swap)) {
                compose_scene(s);
                break;
            }
}
