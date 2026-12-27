// SPDX-License-Identifier: MIT
// PE32 DirectInput 8 for the system keyboard and mouse. Both devices follow
// the native events that the process receives for its own windows.
#include "runtime.h"

void *malloc(size_t);
void *calloc(size_t, size_t);
void free(void *);
int wxe_own_window(u32);
int __stdcall SetEvent(u32);
int __stdcall ShowCursor(int);
int wxe_exclusive_pointer(int);
u32 __stdcall GetForegroundWindow(void);
void wxe_stage_input(void);
u32 __stdcall GetWindowThreadProcessId(u32, u32 *);
u32 __stdcall GetCurrentThreadId(void);
void __stdcall AcquireSRWLockExclusive(u32 *);
void __stdcall ReleaseSRWLockExclusive(u32 *);

#define CALL __stdcall
#define BAD 0x80070057u
#define POINTER 0x80004003u
#define UNSUPPORTED 0x80004001u
#define NO_INTERFACE 0x80004002u
#define NOT_ACQUIRED 0x8007000cu
#define INPUT_LOST 0x8007001eu
#define NOT_FOUND 0x80070002u
#define NO_DEVICE 0x80040154u
#define ACQUIRED 0x800700aau
#define NOT_BUFFERED 0x80040207u
#define UNUSED UINT32_MAX
enum {
    AXES = 3,
    BUTTONS = 5,
    OBJECTS = 256,
    EXCLUSIVE = 1,
    FOREGROUND = 4,
    MAX_BUFFER = 4096,
    MOUSE = 0x112,     // DI8DEVTYPE_MOUSE, unknown subtype
    KEYBOARD = 0x413   // DI8DEVTYPE_KEYBOARD, enhanced PC keyboard
};

typedef struct {
    u32 offset, data, time, sequence, app;
} Event;
typedef struct Input {
    void *const *vt;
    u32 refs, wide;
} Input;
typedef struct Device {
    void *const *vt;
    u32 refs, wide, type;
    struct Device *link;
    u32 window, level, acquired, lost, absolute, bytes, notify;
    u32 offsets[OBJECTS];
    u32 app[OBJECTS];
    u8 keys[OBJECTS];
    int axis[AXES], total[AXES];
    Event *events;
    u32 capacity, head, count, overflow;
} Device;

static void *const input_vt[11], *const device_vt[32];
static u32 lock, sequence;
static Device *devices;
static int last[2], positioned;

static void enter(void) { AcquireSRWLockExclusive(&lock); }
static u32 leave(u32 result) {
    ReleaseSRWLockExclusive(&lock);
    return result;
}
static int same(const u32 *a, const u32 *b) { return !__builtin_memcmp(a, b, 16); }
static const u32 mouse_guid[] = {0x6f1d2b60, 0x11cfd5a0, 0x4544c7bf, 0x00005453};
static const u32 keyboard_guid[] = {0x6f1d2b61, 0x11cfd5a0, 0x4544c7bf, 0x00005453};
static const u32 unknown_iid[] = {0, 0, 0xc0, 0x46000000};
static const u32 input_iid[] = {0xbf798030, 0x4da2483a, 0x645d99aa, 0x009736ed};
static const u32 device_iid[] = {0x54d41080, 0x4833dc15, 0x8f741ba4, 0x7981a373};
static const u32 axis_guid[] = {0xa36d02e0, 0x11cfc9f3, 0x4544c7bf, 0x00005453};
static const u32 key_guid[] = {0x55728220, 0x11cfd33c, 0x4544c7bf, 0x00005453};
// The Unicode interface differs from the ANSI one only in Data1.
static int interface(const u32 *iid, const u32 *ansi, u32 wide) {
    return iid[0] == ansi[0] + wide && !__builtin_memcmp(iid + 1, ansi + 1, 12);
}

static const char row1[] = "1234567890-=", row2[] = "QWERTYUIOP[]", row3[] = "ASDFGHJKL;'`", row4[] = "\\ZXCVBNM,./";
static const struct {
    u8 key;
    char name[14];
} names[] = {
    {1, "Esc"},          {14, "Backspace"},   {15, "Tab"},          {28, "Enter"},       {29, "Ctrl"},
    {42, "Shift"},       {54, "Right Shift"}, {55, "Num *"},        {56, "Alt"},         {57, "Space"},
    {58, "Caps Lock"},   {69, "Num Lock"},    {70, "Scroll Lock"},  {71, "Num 7"},       {72, "Num 8"},
    {73, "Num 9"},       {74, "Num -"},       {75, "Num 4"},        {76, "Num 5"},       {77, "Num 6"},
    {78, "Num +"},       {79, "Num 1"},       {80, "Num 2"},        {81, "Num 3"},       {82, "Num 0"},
    {83, "Num Del"},     {86, "<"},           {87, "F11"},          {88, "F12"},         {156, "Num Enter"},
    {157, "Right Ctrl"}, {181, "Num /"},      {183, "Prnt Scrn"},   {184, "Right Alt"},  {197, "Pause"},
    {199, "Home"},       {200, "Up"},         {201, "Page Up"},     {203, "Left"},       {205, "Right"},
    {207, "End"},        {208, "Down"},       {209, "Page Down"},   {210, "Insert"},     {211, "Delete"},
    {219, "Left Windows"}, {220, "Right Windows"}, {221, "Application"},
};
// Empty for scan codes without a key.
static void key_name(u32 key, char out[16]) {
    out[0] = out[1] = 0;
    if (key >= 2 && key <= 13) out[0] = row1[key - 2];
    else if (key >= 16 && key <= 27) out[0] = row2[key - 16];
    else if (key >= 30 && key <= 41) out[0] = row3[key - 30];
    else if (key >= 43 && key <= 53) out[0] = row4[key - 43];
    else if (key >= 59 && key <= 68) {
        out[0] = 'F';
        out[1] = key == 68 ? '1' : (char)('1' + key - 59);
        out[2] = key == 68 ? '0' : 0;
        out[3] = 0;
    } else
        for (u32 i = 0; i < sizeof names / sizeof *names; ++i)
            if (names[i].key == key) __builtin_memcpy(out, names[i].name, sizeof names[i].name);
}
static u32 object_count(const Device *d) { return d->type == MOUSE ? AXES + BUTTONS : OBJECTS; }
static int exists(const Device *d, u32 object) {
    char name[16];
    if (d->type == MOUSE) return object < AXES + BUTTONS;
    key_name(object, name);
    return object < OBJECTS && name[0];
}
// DIDFT_RELAXIS or DIDFT_PSHBUTTON with the instance number.
static u32 object_type(const Device *d, u32 object) { return (d->type == MOUSE && object < AXES ? 1 : 4) | object << 8; }

// Caller holds the lock.
static void record(Device *d, u32 object, u32 value, u32 time) {
    if (d->offsets[object] == UNUSED) return;
    if (d->capacity) {
        if (d->count == d->capacity)
            d->overflow = 1;
        else {
            Event *e = &d->events[(d->head + d->count++) % d->capacity];
            *e = (Event){d->offsets[object], value, time, sequence, d->app[object]};
        }
    }
    if (d->notify) SetEvent(d->notify);
}
static int focused(const Device *d) { return !(d->level & FOREGROUND) || wxe_own_window(GetForegroundWindow()); }
// Caller holds the lock.
static void own_pointer(void) {
    int wanted = 0;
    for (const Device *d = devices; d; d = d->link) wanted |= d->type == MOUSE && d->acquired && (d->level & EXCLUSIVE);
    wxe_exclusive_pointer(wanted);
}
static void drop(Device *d, int lost) {
    if (!d->acquired) return;
    d->acquired = 0;
    d->lost = lost;
    if (d->type == MOUSE && (d->level & EXCLUSIVE)) {
        own_pointer();
        ShowCursor(1);
    }
    if (lost && d->notify) SetEvent(d->notify);
}
static void press(u32 type, u32 object, int down, u32 time) {
    for (Device *d = devices; d; d = d->link) {
        if (d->type != type || !d->acquired || d->keys[object] == (down ? 128 : 0)) continue;
        d->keys[object] = down ? 128 : 0;
        record(d, object, down ? 128 : 0, time);
    }
}
static void move(u32 axis, int delta, u32 time) {
    if (!delta) return;
    for (Device *d = devices; d; d = d->link) {
        if (d->type != MOUSE || !d->acquired) continue;
        d->axis[axis] += delta;
        d->total[axis] += delta;
        record(d, axis, d->absolute ? d->total[axis] : delta, time);
    }
}
// Called by the message pump for each native event, without its lock.
// Mouse positions are in screen coordinates. `motion` replaces them while
// the pointer is captured.
void wxe_input_event(u32 msg, u32 w, u32 l, int x, int y, const int *motion) {
    if (!__atomic_load_n(&devices, __ATOMIC_ACQUIRE)) return;
    int key = msg == 0x100 || msg == 0x101 || msg == 0x104 || msg == 0x105;
    if (!key && (msg < 0x200 || msg > 0x20d)) return;
    u32 time = GetTickCount();
    enter();
    ++sequence;
    if (key) {
        u32 scan = ((l >> 16) & 127) | ((l >> 24) & 1) << 7;
        if (w == 0x13) scan = 197;      // VK_PAUSE shares its scan code
        if (w == 0x90) scan = 69;       // with VK_NUMLOCK
        if (scan) press(KEYBOARD, scan, !(msg & 1), time);
    } else if (msg == 0x20a)
        move(2, (int16_t)(w >> 16), time);
    else {
        if (motion) {
            move(0, motion[0], time);
            move(1, motion[1], time);
        } else if (positioned) {
            move(0, x - last[0], time);
            move(1, y - last[1], time);
        }
        own_pointer();
        last[0] = x;
        last[1] = y;
        positioned = !motion;
        // Down, up and double click for left, right, middle and X buttons.
        if (msg > 0x200 && msg != 0x20a) {
            u32 n = msg < 0x20a ? msg - 0x201 : msg - 0x20b + 9;
            u32 button = n / 3;
            if (button == 3 && (w >> 16) == 2) button = 4;
            press(MOUSE, AXES + button, n % 3 != 1, time);
        }
    }
    leave(0);
}
// Applications may poll a device without running their message loop.
static void refresh(const Device *d) {
    u32 process;
    if (d->window && GetWindowThreadProcessId(d->window, &process) == GetCurrentThreadId()) wxe_stage_input();
}
// Returns zero while the device delivers data.
static u32 check(Device *d) {
    if (d->acquired && !focused(d)) drop(d, 1);
    if (d->acquired) return 0;
    if (!d->lost) return NOT_ACQUIRED;
    d->lost = 0;
    return INPUT_LOST;
}

static u32 CALL device_retain(Device *d) { return __atomic_add_fetch(&d->refs, 1, __ATOMIC_RELAXED); }
static u32 CALL device_release(Device *d) {
    enter();
    u32 left = __atomic_sub_fetch(&d->refs, 1, __ATOMIC_ACQ_REL);
    if (!left) {
        drop(d, 0);
        for (Device **p = &devices; *p; p = &(*p)->link)
            if (*p == d) {
                *p = d->link;
                break;
            }
        free(d->events);
        free(d);
    }
    return leave(left);
}
static u32 CALL device_query(Device *d, const u32 *iid, void **out) {
    if (!iid || !out) return POINTER;
    *out = NULL;
    if (!same(iid, unknown_iid) && !interface(iid, device_iid, d->wide)) return NO_INTERFACE;
    device_retain(d);
    *out = d;
    return 0;
}
static u32 CALL capabilities(Device *d, u32 *caps) {
    if (!caps || (caps[0] != 24 && caps[0] != 44)) return BAD;
    __builtin_memset(caps + 1, 0, caps[0] - 4);
    caps[1] = 1; // DIDC_ATTACHED
    caps[2] = d->type;
    caps[3] = d->type == MOUSE ? AXES : 0;
    caps[4] = 0;
    for (u32 i = caps[3]; i < object_count(d); ++i) caps[4] += exists(d, i);
    return 0;
}
static void put_text(void *out, u32 wide, u32 offset, u32 index, const char *text) {
    // ANSI and Unicode records share their layout except for text of 260 units.
    if (wide) {
        u16 *p = (u16 *)((u8 *)out + offset + index * 520);
        do *p++ = (u8)*text;
        while (*text++);
    } else {
        char *p = (char *)out + offset + index * 260;
        do *p++ = *text;
        while (*text++);
    }
}
static u32 object_size(u32 wide) { return wide ? 576 : 316; }
static void describe(const Device *d, u32 object, void *out) {
    static const char axes[3][8] = {"X-axis", "Y-axis", "Wheel"};
    char text[16] = "Button 0";
    u32 *p = out;
    __builtin_memset(out, 0, object_size(d->wide));
    p[0] = object_size(d->wide);
    const u32 *guid = d->type == MOUSE ? axis_guid : key_guid;
    __builtin_memcpy(p + 1, guid, 16);
    if (d->type == MOUSE) p[1] += object < AXES ? object : 0x10; // GUID_Button
    p[5] = d->type != MOUSE ? object : object < AXES ? object * 4 : 12 + object - AXES;
    p[6] = object_type(d, object);
    if (d->type != MOUSE) key_name(object, text);
    else if (object < AXES) __builtin_memcpy(text, axes[object], 8);
    else text[7] = (char)('0' + object - AXES);
    put_text(out, d->wide, 32, 0, text);
}
typedef int(CALL *EnumObject)(const void *, void *);
static int selected(const Device *d, u32 object, u32 filter) {
    u32 type = object_type(d, object);
    if (!(filter & 0xff) && !(filter & 0xffff00)) return 1; // DIDFT_ALL
    return (type & filter & 0xff) && ((filter & 0xffff00) == 0 || (filter & 0xffff00) == 0xffff00 ||
                                      ((filter ^ type) & 0xffff00) == 0);
}
static u32 CALL enum_objects(Device *d, EnumObject callback, void *context, u32 filter) {
    u32 item[144];
    if (!callback) return BAD;
    for (u32 i = 0; i < object_count(d); ++i) {
        if (!exists(d, i) || !selected(d, i, filter)) continue;
        describe(d, i, item);
        if (!callback(item, context)) break;
    }
    return 0;
}
// DIPH_DEVICE, DIPH_BYOFFSET and DIPH_BYID. OBJECTS stands for the device.
static u32 locate(const Device *d, u32 value, u32 how) {
    if (how == 0) return value ? UNUSED : OBJECTS;
    for (u32 i = 0; i < object_count(d); ++i)
        if (exists(d, i) && (how == 1 ? d->bytes && d->offsets[i] == value : how == 2 && object_type(d, i) == value))
            return i;
    return UNUSED;
}
static u32 CALL get_property(Device *d, u32 id, u32 *p) {
    if (!p || p[1] != 16 || p[0] < 20) return BAD;
    u32 object = locate(d, p[2], p[3]);
    if (object == UNUSED) return NOT_FOUND;
    switch (id) {
    case 1: p[4] = d->capacity; return 0;
    case 2: p[4] = !d->absolute; return 0;
    case 3:
        if (object >= AXES || d->type != MOUSE) return UNSUPPORTED;
        p[4] = object == 2 ? 120 : 1;
        return 0;
    case 4:
        if (object >= AXES || d->type != MOUSE) return UNSUPPORTED;
        if (p[0] < 24) return BAD;
        p[4] = 0x80000000; // DIPROPRANGE_NOMIN, DIPROPRANGE_NOMAX
        p[5] = 0x7fffffff;
        return 0;
    case 22:
        if (object == OBJECTS) return UNSUPPORTED;
        p[4] = d->app[object];
        return 0;
    }
    return UNSUPPORTED;
}
static u32 CALL set_property(Device *d, u32 id, const u32 *p) {
    if (!p || p[1] != 16 || p[0] < 20) return BAD;
    u32 object = locate(d, p[2], p[3]);
    if (object == UNUSED) return NOT_FOUND;
    if (d->acquired && id != 7) return ACQUIRED;
    if (id == 1) {
        if (object != OBJECTS) return UNSUPPORTED;
        u32 n = p[4] > MAX_BUFFER ? MAX_BUFFER : p[4];
        Event *events = n ? malloc(n * sizeof *events) : NULL;
        if (n && !events) return 0x8007000e;
        enter();
        Event *old = d->events;
        d->events = events;
        d->capacity = n;
        d->head = d->count = d->overflow = 0;
        leave(0);
        free(old);
        return 0;
    }
    if (id == 2) {
        if (object != OBJECTS || p[4] > 1) return BAD;
        d->absolute = !p[4];
        return 0;
    }
    if (id == 22) {
        if (object == OBJECTS) return UNSUPPORTED;
        d->app[object] = p[4];
        return 0;
    }
    return UNSUPPORTED;
}
static u32 CALL acquire(Device *d) {
    if (!d->bytes) return BAD;
    if (!focused(d)) return 0x80070005; // DIERR_OTHERAPPHASPRIO
    enter();
    if (d->acquired) return leave(1);
    __builtin_memset(d->keys, 0, sizeof d->keys);
    for (u32 i = 0; i < AXES; ++i) d->axis[i] = d->total[i] = 0;
    d->head = d->count = d->overflow = d->lost = 0;
    d->acquired = 1;
    if (d->type == MOUSE && (d->level & EXCLUSIVE)) {
        ShowCursor(0);
        own_pointer();
    }
    return leave(0);
}
static u32 CALL unacquire(Device *d) {
    enter();
    u32 result = !d->acquired;
    drop(d, 0);
    d->lost = 0;
    return leave(result);
}
static u32 CALL get_state(Device *d, u32 bytes, u8 *out) {
    if (!out || !d->bytes || bytes != d->bytes) return BAD;
    refresh(d);
    enter();
    u32 status = check(d);
    if (status) return leave(status);
    __builtin_memset(out, 0, bytes);
    for (u32 i = 0; i < object_count(d); ++i) {
        if (d->offsets[i] == UNUSED) continue;
        if (d->type == MOUSE && i < AXES) {
            __builtin_memcpy(out + d->offsets[i], d->absolute ? &d->total[i] : &d->axis[i], 4);
            d->axis[i] = 0;
        } else
            out[d->offsets[i]] = d->keys[i];
    }
    return leave(0);
}
static u32 CALL get_data(Device *d, u32 size, u8 *out, u32 *count, u32 flags) {
    if (!count || size != sizeof(Event) || flags & ~1u) return BAD;
    if (!d->capacity) return NOT_BUFFERED;
    refresh(d);
    enter();
    u32 status = check(d);
    if (status) return leave(status);
    u32 n = *count < d->count ? *count : d->count;
    if (out)
        for (u32 i = 0; i < n; ++i)
            __builtin_memcpy(out + i * size, &d->events[(d->head + i) % d->capacity], size);
    *count = n;
    status = d->overflow; // DI_BUFFEROVERFLOW
    if (!(flags & 1)) {   // DIGDD_PEEK
        d->head = (d->head + n) % d->capacity;
        d->count -= n;
        d->overflow = 0;
    }
    return leave(status);
}
static u32 CALL set_format(Device *d, const u32 *format) {
    if (!format || format[0] != 24 || format[1] != 16 || !format[3] || format[3] % 4 || format[3] > 65536 ||
        format[4] > 4096 || (format[4] && !format[5]))
        return BAD;
    if (d->acquired) return ACQUIRED;
    u32 offsets[OBJECTS];
    for (u32 i = 0; i < OBJECTS; ++i) offsets[i] = UNUSED;
    const u32 *wanted = PTR(format[5]);
    for (u32 i = 0; i < format[4]; ++i, wanted += 4) {
        const u32 *guid = PTR(wanted[0]);
        u32 at = wanted[1], type = wanted[2], instance = (type >> 8) & 0xffff, found = UNUSED;
        for (u32 j = 0; j < object_count(d) && found == UNUSED; ++j) {
            u32 own = object_type(d, j), id[4];
            if (offsets[j] != UNUSED || !(own & type & 0xff) || (instance != 0xffff && instance != j)) continue;
            if (guid) {
                __builtin_memcpy(id, d->type == MOUSE ? axis_guid : key_guid, 16);
                if (d->type == MOUSE) id[0] += j < AXES ? j : 0x10;
                if (!same(id, guid)) continue;
            }
            found = j;
        }
        if (found == UNUSED) {
            if (type >> 31) continue; // DIDFT_OPTIONAL
            return BAD;
        }
        u32 width = d->type == MOUSE && found < AXES ? 4 : 1;
        if (at > format[3] - width || (width == 4 && at % 4)) return BAD;
        offsets[found] = at;
    }
    enter();
    __builtin_memcpy(d->offsets, offsets, sizeof offsets);
    d->bytes = format[3];
    if (format[2] & 3) d->absolute = (format[2] & 1) != 0;
    return leave(0);
}
static u32 CALL set_notification(Device *d, u32 event) {
    if (d->acquired) return ACQUIRED;
    d->notify = event;
    return 0;
}
static u32 CALL cooperative(Device *d, u32 window, u32 level) {
    u32 access = level & 3, focus = level & 12;
    if (level & ~31u || (access != 1 && access != 2) || (focus != 4 && focus != 8)) return BAD;
    if (window ? !wxe_own_window(window) : access == EXCLUSIVE || focus == FOREGROUND) return 0x80070006;
    // Exclusive background access would hide the pointer from other programs.
    if (access == EXCLUSIVE && focus != FOREGROUND) return UNSUPPORTED;
    if (d->acquired) return ACQUIRED;
    d->window = window;
    d->level = level;
    return 0;
}
static u32 CALL object_info(Device *d, void *out, u32 value, u32 how) {
    if (!out || *(u32 *)out != object_size(d->wide)) return BAD;
    u32 object = locate(d, value, how);
    if (object == OBJECTS) return BAD;
    if (object == UNUSED) return NOT_FOUND;
    describe(d, object, out);
    return 0;
}
static u32 device_size(u32 wide) { return wide ? 1100 : 580; }
static void instance(u32 type, u32 wide, void *out) {
    u32 *p = out, bytes = device_size(wide);
    __builtin_memset(out, 0, bytes);
    p[0] = bytes;
    const u32 *guid = type == MOUSE ? mouse_guid : keyboard_guid;
    __builtin_memcpy(p + 1, guid, 16);
    __builtin_memcpy(p + 5, guid, 16);
    p[9] = type;
    for (u32 i = 0; i < 2; ++i) put_text(out, wide, 40, i, type == MOUSE ? "Mouse" : "Keyboard");
    *(u32 *)((u8 *)out + bytes - 4) = type == MOUSE ? 0x20001 : 0x60001; // usage page and usage
}
static u32 CALL device_info(Device *d, void *out) {
    if (!out || *(u32 *)out != device_size(d->wide)) return BAD;
    instance(d->type, d->wide, out);
    return 0;
}
static u32 CALL control_panel(void *self, u32 window, u32 flags) {
    (void)self, (void)window, (void)flags;
    return UNSUPPORTED;
}
static u32 CALL initialize(void *self, u32 module, u32 version) {
    (void)self, (void)module, (void)version;
    return 1; // DI_NOEFFECT
}
static u32 CALL device_initialize(void *self, u32 module, u32 version, const u32 *guid) {
    (void)self, (void)module, (void)version, (void)guid;
    return 1;
}
static u32 CALL no_effect(Device *d, const u32 *guid, const void *effect, void **out, void *outer) {
    (void)d, (void)guid, (void)effect, (void)outer;
    if (out) *out = NULL;
    return UNSUPPORTED;
}
static u32 CALL enum_effects(Device *d, void *callback, void *context, u32 type) {
    (void)d, (void)context, (void)type;
    return callback ? 0 : BAD;
}
static u32 CALL unsupported1(Device *d, u32 a) {
    (void)d, (void)a;
    return UNSUPPORTED;
}
static u32 CALL unsupported2(Device *d, u32 a, u32 b) {
    (void)d, (void)a, (void)b;
    return UNSUPPORTED;
}
static u32 CALL unsupported3(Device *d, u32 a, u32 b, u32 c) {
    (void)d, (void)a, (void)b, (void)c;
    return UNSUPPORTED;
}
static u32 CALL unsupported4(Device *d, u32 a, u32 b, u32 c, u32 e) {
    (void)d, (void)a, (void)b, (void)c, (void)e;
    return UNSUPPORTED;
}
static u32 CALL poll(Device *d) {
    refresh(d);
    enter();
    u32 status = check(d);
    return leave(status ? status : 1); // no polling needed
}

static u32 CALL input_retain(Input *i) { return __atomic_add_fetch(&i->refs, 1, __ATOMIC_RELAXED); }
static u32 CALL input_release(Input *i) {
    u32 left = __atomic_sub_fetch(&i->refs, 1, __ATOMIC_ACQ_REL);
    if (!left) free(i);
    return left;
}
static u32 CALL input_query(Input *i, const u32 *iid, void **out) {
    if (!iid || !out) return POINTER;
    *out = NULL;
    if (!same(iid, unknown_iid) && !interface(iid, input_iid, i->wide)) return NO_INTERFACE;
    input_retain(i);
    *out = i;
    return 0;
}
static u32 device_type(const u32 *guid) {
    return same(guid, mouse_guid) ? MOUSE : same(guid, keyboard_guid) ? KEYBOARD : 0;
}
static u32 CALL create_device(Input *i, const u32 *guid, Device **out, void *outer) {
    if (!guid || !out) return POINTER;
    *out = NULL;
    if (outer) return 0x80040110;
    u32 type = device_type(guid);
    if (!type) return NO_DEVICE;
    Device *d = calloc(1, sizeof *d);
    if (!d) return 0x8007000e;
    d->vt = device_vt;
    d->refs = 1;
    d->wide = i->wide;
    d->type = type;
    d->level = 2 | 8;
    for (u32 j = 0; j < OBJECTS; ++j) {
        d->offsets[j] = UNUSED;
        d->app[j] = UINT32_MAX;
    }
    enter();
    d->link = devices;
    __atomic_store_n(&devices, d, __ATOMIC_RELEASE);
    leave(0);
    *out = d;
    return 0;
}
static u32 CALL enum_devices(Input *i, u32 filter, EnumObject callback, void *context, u32 flags) {
    static const u32 types[] = {MOUSE, KEYBOARD};
    u32 item[275];
    if (!callback || flags & ~0x70101u) return BAD;
    if (flags & 0x100) return 0; // DIEDFL_FORCEFEEDBACK
    for (u32 j = 0; j < 2; ++j) {
        // DI8DEVCLASS_ALL, _POINTER and _KEYBOARD, or one device type.
        if (filter && filter != j + 2 && filter != (types[j] & 255)) continue;
        instance(types[j], i->wide, item);
        if (!callback(item, context)) break;
    }
    return 0;
}
static u32 CALL device_status(Input *i, const u32 *guid) {
    (void)i;
    return !guid ? POINTER : device_type(guid) ? 0 : NO_DEVICE;
}
static u32 CALL find_device(Input *i, const u32 *guid, const void *name, u32 *out) {
    (void)i, (void)guid, (void)name;
    if (!out) return POINTER;
    return NO_DEVICE;
}
static u32 CALL by_semantics(Input *i, const void *user, void *format, void *callback, void *context, u32 flags) {
    (void)i, (void)user, (void)format, (void)callback, (void)context, (void)flags;
    return UNSUPPORTED;
}

static void *const input_vt[11] = {
    input_query, input_retain, input_release, create_device, enum_devices, device_status,
    control_panel, initialize, find_device, by_semantics, unsupported4,
};
static void *const device_vt[32] = {
    device_query, device_retain, device_release, capabilities, enum_objects, get_property, set_property, acquire,
    unacquire, get_state, get_data, set_format, set_notification, cooperative, object_info, device_info,
    control_panel, device_initialize, no_effect, enum_effects, unsupported2, unsupported1, unsupported1, unsupported3,
    unsupported1, poll, unsupported4, unsupported4, unsupported4, unsupported3, unsupported3, unsupported1,
};
u32 WIN(DirectInput8Create, 20) DirectInput8Create(u32 module, u32 version, const u32 *iid, Input **out, void *outer) {
    if (!out || !iid) return POINTER;
    *out = NULL;
    if (!module) return BAD;
    if (outer) return 0x80040110;
    if (!version) return 0x80070015;
    if (version != 0x800) return version > 0x800 ? 0x8007047e : 0x80070481;
    u32 wide = interface(iid, input_iid, 1);
    if (!wide && !same(iid, unknown_iid) && !interface(iid, input_iid, 0)) return NO_INTERFACE;
    Input *i = malloc(sizeof *i);
    if (!i) return 0x8007000e;
    *i = (Input){input_vt, 1, wide};
    *out = i;
    return 0;
}
