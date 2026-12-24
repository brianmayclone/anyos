// SPDX-License-Identifier: MIT
#include "target.h"
#include "scene.h"
#include "visual.h"

__declspec(dllimport) unsigned GetWindowThreadProcessId(uintptr_t, unsigned *);
__declspec(dllimport) unsigned GetCurrentProcessId(void);
__declspec(dllimport) intptr_t GetWindowLongPtrW(uintptr_t, int);
__declspec(dllimport) int WxeChildLayer(uintptr_t, uintptr_t, uintptr_t, uintptr_t);
static const Guid dc_target_id = {0xeacdd04c,0x117e,0x4e17,{0x88,0xf4,0xd1,0xb1,0x2b,0x0e,0x3d,0x89}};

static Hr target_query(Object *o, const Guid *iid, void **out) { return simple_query(o, iid, &dc_target_id, out); }
static unsigned target_release(Target *t) {
    unsigned n = __atomic_sub_fetch(&t->base.refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    comp_lock();
    for (Target **p = &t->device->targets; *p; p = &(*p)->next)
        if (*p == t) {
            *p = t->next;
            break;
        }
    Scene *s = t->scene;
    s->targets[t->top] = NULL;
    compose_scene(s); // uncovers the window
    if (!s->targets[!t->top]) {
        for (Scene **p = &comp_scenes; *p; p = &(*p)->next)
            if (*p == s) {
                *p = s->next;
                break;
            }
    } else s = NULL;
    if (t->pending) t->pending->rooted = 0;
    comp_unlock();
    if (s) {
        if (s->store) HeapFree(GetProcessHeap(), 0, s->store);
        HeapFree(GetProcessHeap(), 0, s);
    }
    if (t->pending) visual_release(t->pending);
    if (t->live) visual_release(t->live);
    comp_release(t->device);
    HeapFree(GetProcessHeap(), 0, t);
    return 0;
}
static Hr target_root(Target *t, Visual *v) {
    if (v && (v->base.methods != visual_methods || v->device != t->device)) return DC_INVALID;
    comp_lock();
    Visual *old = t->pending;
    if (v && v != old && (v->parent || v->rooted)) {
        comp_unlock();
        return DC_INVALID;
    }
    if (v) {
        com_retain(&v->base);
        v->rooted = 1;
    }
    if (old && old != v) old->rooted = 0;
    t->pending = v;
    comp_unlock();
    if (old) visual_release(old);
    return 0;
}
static const void *const target_methods[] = {target_query, com_retain, target_release, target_root};

Hr comp_target(CompDevice *d, uintptr_t window, int top, void **out) {
    if (!out) return DC_INVALID;
    *out = NULL;
    unsigned process = 0;
    if (!window || !GetWindowThreadProcessId(window, &process)) return DC_INVALID;
    if (process != GetCurrentProcessId()) return DC_DENIED;
    Target *t = HeapAlloc(GetProcessHeap(), 8, sizeof(*t));
    Scene *fresh = HeapAlloc(GetProcessHeap(), 8, sizeof(*fresh)), *s;
    Hr hr = t && fresh ? 0 : NO_MEMORY;
    top = !!top;
    if (!hr) {
        comp_lock();
        for (s = comp_scenes; s && s->window != window; s = s->next) {}
        if (s && s->targets[top]) hr = DC_COMPOSED;
        else {
            if (!s) {
                s = fresh;
                fresh = NULL;
                s->window = window;
                // WS_EX_NOREDIRECTIONBITMAP on a child: what the visuals leave
                // open shows the windows below. Layer mode 4 keeps the alpha.
                s->clear = (GetWindowLongPtrW(window, -20) & 0x200000) && WxeChildLayer(window, 4, 0, 0);
                s->next = comp_scenes;
                comp_scenes = s;
            }
            t->base = (Object){target_methods, 1};
            t->device = d;
            t->scene = s;
            t->top = top;
            t->next = d->targets;
            d->targets = t;
            s->targets[top] = t;
            com_retain(&d->base);
            *out = t;
        }
        comp_unlock();
    }
    if (fresh) HeapFree(GetProcessHeap(), 0, fresh);
    if (hr && t) HeapFree(GetProcessHeap(), 0, t);
    return hr;
}
