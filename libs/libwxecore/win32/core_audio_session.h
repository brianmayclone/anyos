// SPDX-License-Identifier: MIT
// Sound sessions: the volume of a program, what a mixer shows for it, and who
// wants to know about changes. All clients of a program that name the same
// session share it, no name stands for the usual one. Part of core_audio.c.
#ifndef WXE_CORE_AUDIO_SESSION_H
#define WXE_CORE_AUDIO_SESSION_H
DISPATCH_IMPORT int API QueueUserWorkItem(u32(API *)(void *), void *, u32);
enum { SESSIONS = 16, LISTENERS = 8 };
typedef struct Listener Listener; // IAudioSessionEvents
struct Session {
    Guid id, group;
    float volume;
    int used, mute;
    u32 playing; // clients that run
    u16 *text[2]; // display name and icon path
    Listener *listeners[LISTENERS];
};
static Session sessions[SESSIONS]; // kept until the program ends
static int session_lock;
static void enter_sessions(void) {
    while (__atomic_exchange_n(&session_lock, 1, __ATOMIC_ACQUIRE)) Sleep(1);
}
static u32 leave_sessions(u32 hr) {
    __atomic_store_n(&session_lock, 0, __ATOMIC_RELEASE);
    return hr;
}
static Session *session_of(const Guid *id) {
    static const Guid usual;
    if (!id) id = &usual;
    Session *found = NULL, *room = NULL;
    enter_sessions();
    for (int i = 0; i < SESSIONS && !found; ++i) {
        if (sessions[i].used && same(&sessions[i].id, id)) found = &sessions[i];
        if (!sessions[i].used && !room) room = &sessions[i];
    }
    if (!found && room) found = room, room->used = 1, room->id = *id, room->volume = 1;
    leave_sessions(0);
    return found;
}

// Listeners hear of a change on another thread, as on Windows: a program may
// hold a lock of its own while it asks for the change.
enum { NAME_CHANGED = 3, ICON_CHANGED, VOLUME_CHANGED, GROUP_CHANGED = 7, STATE_CHANGED };
typedef struct {
    u32 what, state;
    float volume;
    int mute, named;
    Guid context, group;
    u16 *text;
    Listener *to[LISTENERS];
} News;
#define EVENT(l, at, ...) ((u32(API *)(Listener *, ##__VA_ARGS__))(*(void *const *const *)(l))[at])
static u32 API tell(void *data) {
    News *n = data;
    const Guid *context = n->named ? &n->context : NULL;
    for (int i = 0; i < LISTENERS; ++i) {
        Listener *l = n->to[i];
        if (!l) continue;
        if (n->what == NAME_CHANGED || n->what == ICON_CHANGED)
            EVENT(l, n->what, const u16 *, const Guid *)(l, n->text, context);
        else if (n->what == VOLUME_CHANGED) EVENT(l, 5, float, int, const Guid *)(l, n->volume, n->mute, context);
        else if (n->what == GROUP_CHANGED) EVENT(l, 7, const Guid *, const Guid *)(l, &n->group, context);
        else EVENT(l, 8, u32)(l, n->state);
        EVENT(l, 2)(l);
    }
    free(n->text);
    free(n);
    return 0;
}
static u16 *text_copy(const u16 *text, size_t *size) {
    size_t n = 0;
    while (text[n++]);
    u16 *own = calloc(n, sizeof *own);
    if (own) __builtin_memcpy(own, text, n * sizeof *own);
    if (size) *size = n * sizeof *own;
    return own;
}
// The lock of the sessions is held.
static void changed(Session *s, u32 what, const Guid *context) {
    int heard = 0;
    for (int i = 0; i < LISTENERS; ++i) heard |= s->listeners[i] != NULL;
    News *n = heard ? calloc(1, sizeof *n) : NULL;
    if (!n) return;
    n->what = what, n->volume = s->volume, n->mute = s->mute, n->group = s->group;
    n->state = s->playing != 0;
    if (context) n->named = 1, n->context = *context;
    if (what == NAME_CHANGED || what == ICON_CHANGED) n->text = text_copy(s->text[what - NAME_CHANGED], NULL);
    for (int i = 0; i < LISTENERS; ++i)
        if ((n->to[i] = s->listeners[i])) EVENT(n->to[i], 1)(n->to[i]);
    if (!QueueUserWorkItem(tell, n, 0)) tell(n);
}
static void session_plays(Session *s, int plays) {
    enter_sessions();
    const u32 before = s->playing;
    s->playing += plays ? 1 : (u32)-1;
    if (!before != !s->playing) changed(s, STATE_CHANGED, NULL);
    leave_sessions(0);
}

// ISimpleAudioVolume
static u32 API volume_set(Object *o, float level, const Guid *context) {
    if (!(level >= 0 && level <= 1)) return INVALID;
    enter_sessions();
    int other = o->session->volume != level;
    o->session->volume = level;
    if (other) changed(o->session, VOLUME_CHANGED, context);
    return leave_sessions(0);
}
static u32 API volume_get(Object *o, float *out) {
    if (!out) return POINTER;
    *out = o->session->volume;
    return 0;
}
static u32 API mute_set(Object *o, int mute, const Guid *context) {
    enter_sessions();
    int other = o->session->mute != (mute != 0);
    o->session->mute = mute != 0;
    if (other) changed(o->session, VOLUME_CHANGED, context);
    return leave_sessions(0);
}
static u32 API mute_get(Object *o, int *out) {
    if (!out) return POINTER;
    *out = o->session->mute;
    return 0;
}

// IAudioSessionControl
static u32 API session_state(Object *o, u32 *out) {
    if (!out) return POINTER;
    enter_sessions();
    *out = o->session->playing != 0; // AudioSessionStateInactive, AudioSessionStateActive
    return leave_sessions(0);
}
static u32 text_get(Session *s, int which, void **out) {
    static const u16 empty[1];
    if (!out) return POINTER;
    enter_sessions();
    const u16 *text = s->text[which] ? s->text[which] : empty;
    size_t n = 0;
    while (text[n++]);
    return leave_sessions(copy(text, n * sizeof *text, out));
}
static u32 text_set(Session *s, int which, const u16 *text, const Guid *context) {
    if (!text) return POINTER;
    u16 *own = text_copy(text, NULL);
    if (!own) return OOM;
    enter_sessions();
    u16 *old = s->text[which];
    s->text[which] = own;
    changed(s, NAME_CHANGED + (u32)which, context);
    leave_sessions(0);
    free(old);
    return 0;
}
static u32 API session_name(Object *o, void **out) { return text_get(o->session, 0, out); }
static u32 API session_set_name(Object *o, const u16 *text, const Guid *c) { return text_set(o->session, 0, text, c); }
static u32 API session_icon(Object *o, void **out) { return text_get(o->session, 1, out); }
static u32 API session_set_icon(Object *o, const u16 *text, const Guid *c) { return text_set(o->session, 1, text, c); }
static u32 API session_group(Object *o, Guid *out) {
    if (!out) return POINTER;
    enter_sessions();
    *out = o->session->group;
    return leave_sessions(0);
}
static u32 API session_set_group(Object *o, const Guid *group, const Guid *context) {
    if (!group) return POINTER;
    enter_sessions();
    o->session->group = *group;
    changed(o->session, GROUP_CHANGED, context);
    return leave_sessions(0);
}
static u32 API session_listen(Object *o, Listener *l) {
    if (!l) return POINTER;
    EVENT(l, 1)(l);
    enter_sessions();
    for (int i = 0; i < LISTENERS; ++i)
        if (!o->session->listeners[i]) {
            o->session->listeners[i] = l;
            return leave_sessions(0);
        }
    leave_sessions(0);
    EVENT(l, 2)(l);
    return OOM;
}
static u32 API session_unlisten(Object *o, Listener *l) {
    if (!l) return POINTER;
    enter_sessions();
    for (int i = 0; i < LISTENERS; ++i)
        if (o->session->listeners[i] == l) {
            o->session->listeners[i] = NULL;
            leave_sessions(0);
            EVENT(l, 2)(l);
            return 0;
        }
    return leave_sessions(NOT_FOUND);
}

// IAudioSessionManager, from the device. A session may come before its client.
static u32 session_view(const Guid *id, u32 kind, Object **out) {
    if (!out) return POINTER;
    *out = NULL;
    Session *s = session_of(id);
    if (!s || !(*out = make(kind))) return OOM;
    (*out)->session = s;
    return 0;
}
static u32 API manager_control(Object *o, const Guid *id, u32 flags, Object **out) {
    (void)o, (void)flags;
    return session_view(id, SESSION, out);
}
static u32 API manager_volume(Object *o, const Guid *id, u32 flags, Object **out) {
    (void)o, (void)flags; // sessions of other programs are out of reach
    return session_view(id, VOLUME, out);
}
#endif
