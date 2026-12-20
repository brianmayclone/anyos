// SPDX-License-Identifier: MIT
// TrackMouseEvent is per input queue. A leave cancels both subscriptions,
// whereas a hover consumes only the hover request.
typedef struct {
    u32 size, flags;
    uintptr_t h;
    u32 timeout;
} MouseRequest;
enum { M_HOVER=1, M_LEAVE=2, M_NC=16, M_QUERY=0x40000000, M_CANCEL=0x80000000 };
typedef struct {
    MouseRequest request;
    u32 tid, start, checked, buttons;
    int x, y;
} MouseTrack;
static MouseTrack tracking[THREADS];
static u32 trackers;
static unsigned queue_slot(u32 tid);

static void clear_tracking(MouseTrack *t) {
    if (t->tid) {
        *t = (MouseTrack){0};
        --trackers;
    }
}

static void discard_tracking(u32 tid, uintptr_t h) {
    unsigned i = queue_slot(tid);
    if (i < THREADS && (!h || tracking[i].request.h == h))
        clear_tracking(&tracking[i]);
}

static int track_position(uintptr_t h, int nc, int *point) {
    int r[4], client[4];
    if (!GetCursorPos(point) || !GetWindowRect(h,r) || !GetClientRect(h,client)) return 0;
    int screen[] = {point[0],point[1]};
    MapWindowPoints(0,h,(u32 *)point,1);
    int inside = point[0]>=0 && point[1]>=0 && point[0]<client[2] && point[1]<client[3];
    if (!nc) return inside;
    point[0] = screen[0];
    point[1] = screen[1];
    return !inside && point[0]>=r[0] && point[1]>=r[1] && point[0]<r[2] && point[1]<r[3];
}

int WIN(TrackMouseEvent,4) TrackMouseEvent(MouseRequest *request) {
    if (!request || request->size != sizeof(MouseRequest) ||
        (request->flags & ~(M_HOVER|M_LEAVE|M_NC|M_QUERY|M_CANCEL))) return fail(87);
    if (!ensure_queue()) return 0;
    u32 tid = me(), flags = request->flags;
    uintptr_t h = request->h;
    enter();
    unsigned idx = queue_slot(tid);
    if (idx == THREADS) { leave(); return fail(1444); }
    MouseTrack *t = &tracking[idx];
    if (flags & M_QUERY) {
        *request = t->tid ? t->request : (MouseRequest){.size=sizeof(MouseRequest)};
        leave();
        return 1;
    }
    if (flags & M_CANCEL) {
        if (t->request.h == h && !((flags ^ t->request.flags) & M_NC)) {
            t->request.flags &= ~(flags & (M_LEAVE|M_HOVER));
            if (!(t->request.flags & (M_LEAVE|M_HOVER))) clear_tracking(t);
        }
        leave();
        return 1;
    }
    leave();
    if (!h || GetWindowThreadProcessId(h,NULL) != tid) return fail(1400);
    if (!(flags & (M_LEAVE|M_HOVER))) return fail(87);
    int p[2];
    int inside = track_position(h,flags & M_NC,p);
    u32 now = GetTickCount();
    enter();
    if (t->request.h != h || ((t->request.flags ^ flags) & M_NC) || !inside)
        clear_tracking(t);
    if (!inside) {
        leave();
        return !(flags & M_LEAVE) || PostMessageW(h,flags & M_NC ? 0x2a2 : 0x2a3,0,0);
    }
    if (!t->tid) ++trackers;
    t->tid = tid;
    t->request.size = sizeof(MouseRequest);
    t->request.h = h;
    t->request.flags |= flags;
    if (flags & M_HOVER) {
        t->request.timeout = request->timeout == UINT32_MAX || !request->timeout ? 400 : request->timeout;
        t->start = now;
        t->x = p[0];
        t->y = p[1];
    }
    t->checked = now;
    leave();
    return 1;
}

// Called with the queue lock held. Do not query window geometry on every
// idle PeekMessage, or deliver duplicates before the application dequeues.
static int poll_tracking(void) {
    if (!trackers || count + reserved == LIMIT) return 0;
    u32 tid = me();
    unsigned i = queue_slot(tid);
    if (i == THREADS || !tracking[i].tid) return 0;
    MouseTrack *t = &tracking[i];
    MouseRequest r = t->request;
    u32 now = GetTickCount();
    int due = (r.flags & M_HOVER) && now - t->start >= r.timeout;
    if (!due && now - t->checked < 16) return 0;
    t->checked = now;
    leave();
    int p[2];
    int inside = track_position(r.h,r.flags & M_NC,p);
    enter();
    if (t->tid != tid || t->request.h != r.h || count + reserved == LIMIT) return 0;
    int nc = r.flags & M_NC;
    WinMessage event = {.h=r.h,.ticks=now};
    if (!inside) {
        clear_tracking(t);
        if (!(r.flags & M_LEAVE)) return 0;
        event.msg = nc ? 0x2a2 : 0x2a3;
    } else {
        if (!(r.flags & M_HOVER)) return 0;
        if ((u32)p[0] - t->x + 2 >= 4 || (u32)p[1] - t->y + 2 >= 4) {
            t->x = p[0];
            t->y = p[1];
            t->start = now;
            return 0;
        }
        if (!due) return 0;
        event.msg = nc ? 0x2a0 : 0x2a1;
        event.l = (u16)p[0] | ((u32)p[1] << 16);
        event.w = nc ? 0 : t->buttons;
        t->request.flags &= ~M_HOVER;
        if (!(r.flags & M_LEAVE)) clear_tracking(t);
    }
    queue[count++] = (Message){.tid=tid,.category=2,.data=event};
    return 1;
}
