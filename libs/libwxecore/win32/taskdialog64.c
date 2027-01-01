// SPDX-License-Identifier: MIT
// COMCTL32 task dialogs for PE32 and PE32+: heading, text, custom and common buttons,
// command links, radio buttons, a check box, a progress bar and the callback.
#include "control_kit.h"
typedef uintptr_t Hwnd;
typedef struct { int left, top, right, bottom; } Rect;
#pragma pack(push, 1)
typedef struct { int id; const u16 *text; } Choice;
typedef struct {
    u32 size;
    Hwnd parent;
    uintptr_t instance;
    u32 flags, common;
    const u16 *title, *icon, *heading, *content;
    u32 button_count;
    const Choice *buttons;
    int default_button;
    u32 radio_count;
    const Choice *radios;
    int default_radio;
    const u16 *check, *expanded, *expanded_label, *collapsed_label, *footer_icon, *footer;
    u32 (__stdcall *callback)(Hwnd, u32, uintptr_t, uintptr_t, uintptr_t);
    uintptr_t data;
    u32 width;
} Config;
#pragma pack(pop)
_Static_assert(sizeof(Config) == (sizeof(Hwnd) == 4 ? 96 : 160), "TASKDIALOGCONFIG");
_Static_assert(sizeof(Choice) == 4 + sizeof(Hwnd), "TASKDIALOG_BUTTON");
extern void *calloc(size_t, size_t);
extern void free(void *);
u16 __stdcall RegisterClassExW(const void *);
int __stdcall IsWindow(Hwnd);
int __stdcall PostMessageW(Hwnd, u32, uintptr_t, uintptr_t);
int __stdcall GetClassNameW(Hwnd, u16 *, int);
u32 __stdcall GetWindowThreadProcessId(Hwnd, u32 *);
u32 __stdcall GetCurrentProcessId(void);
int __stdcall EnableWindow(Hwnd, int);
int __stdcall SetWindowTextW(Hwnd, const u16 *);
int __stdcall GetWindowRect(Hwnd, Rect *);
int __stdcall AdjustWindowRectEx(Rect *, u32, int, u32);
Hwnd __stdcall GetDlgItem(Hwnd, int);
int __stdcall SetForegroundWindow(Hwnd);
int __stdcall GetMessageW(void *, Hwnd, u32, u32);
int __stdcall TranslateMessage(const void *);
intptr_t __stdcall DispatchMessageW(const void *);
int __stdcall IsDialogMessageW(Hwnd, void *);
void __stdcall PostQuitMessage(int);
uintptr_t __stdcall SetTimer(Hwnd, uintptr_t, u32, void *);
int __stdcall KillTimer(Hwnd, uintptr_t);
int __stdcall GetSystemMetrics(int);
u32 __stdcall GetTickCount(void);
uintptr_t __stdcall GetDC(Hwnd);
int __stdcall ReleaseDC(Hwnd, uintptr_t);
uintptr_t __stdcall CreateFontW(int, int, int, int, int, u32, u32, u32, u32, u32, u32, u32, u32, const u16 *);
uintptr_t __stdcall LoadCursorW(uintptr_t, uintptr_t);
uintptr_t __stdcall LoadIconW(uintptr_t, uintptr_t);
int __stdcall LoadStringW(uintptr_t, u32, u16 *, int);

enum { LINKS = 1, HANDLE_ICON = 2, CANCELLABLE = 8, COMMAND_LINKS = 0x10, LINKS_NO_ICON = 0x20, CHECKED = 0x100, PROGRESS = 0x200,
       MARQUEE = 0x400, TIMER = 0x800, NO_DEFAULT_RADIO = 0x4000, CAN_MINIMIZE = 0x8000 };
enum { CREATED, NAVIGATED, CLICKED, LINK, TICK, DESTROYED, RADIO, CONSTRUCTED, CHECK };
enum { ID_HEADING = 0xfe00, ID_CONTENT, ID_ICON, ID_CHECK, ID_PROGRESS, ID_EXPANDED, ID_FOOTER, ID_RADIO = 0xfd00 };
enum { TEXT = 2048, END_DIALOG = 0x400 + 0x3a5 };
typedef struct {
    const Config *c;
    Hwnd window;
    int done, pressed, radio, checked;
    u32 started;
    u16 raw[TEXT], shown[TEXT]; // too large for one stack page
} Dialog;

static u32 notify_dialog(Dialog *d, u32 what, uintptr_t w, uintptr_t l) {
    return d->c->callback ? d->c->callback(d->window, what, w, l, d->c->data) : 0;
}
// A string or the number of a string resource. `out` is empty without one.
static const u16 *string(uintptr_t instance, const u16 *s, u16 *out) {
    *out = 0;
    if (!s) return out;
    if ((uintptr_t)s < 0x10000) {
        LoadStringW(instance, (u32)(uintptr_t)s, out, TEXT);
        return out;
    }
    return s;
}
// <a href="...">text</a> shows as its text only.
static void plain(const u16 *s, u16 *out) {
    u32 n = 0;
    while (*s && n < TEXT - 1) {
        int close = s[0] == '<' && s[1] == '/' && (s[2] | 32) == 'a' && s[3] == '>';
        if (close || (s[0] == '<' && (s[1] | 32) == 'a' && s[2] == ' ')) {
            const u16 *end = s;
            while (*end && *end != '>') ++end;
            if (*end) {
                s = end + 1;
                continue;
            }
        }
        out[n++] = *s++;
    }
    out[n] = 0;
}
// A message of another thread is handled inside GetMessage, which then waits
// on. The posted one lets the loop see that the dialog has ended.
static void end(Dialog *d, int id) {
    d->pressed = id;
    d->done = 1;
    PostMessageW(d->window, 0, 0, 0);
}
static int press(Dialog *d, int id) {
    if (notify_dialog(d, CLICKED, (uintptr_t)id, 0) == 1 || d->done) return 0; // S_FALSE keeps the dialog
    end(d, id);
    return 1;
}
static int has_button(Dialog *d, int id) { return GetDlgItem(d->window, id) != 0; }
static int radio_index(Dialog *d, int id) {
    for (u32 i = 0; i < d->c->radio_count; ++i)
        if (d->c->radios[i].id == id) return (int)i;
    return -1;
}
// The controls also report a state that the dialog itself has set.
static void choose(Dialog *d, int id) {
    if (d->radio == id) return;
    d->radio = id;
    notify_dialog(d, RADIO, (uintptr_t)id, 0);
}
static void tick(Dialog *d, int on) {
    if (d->checked == on) return;
    d->checked = on;
    notify_dialog(d, CHECK, (uintptr_t)on, 0);
}
static uintptr_t __stdcall dialog_proc(Hwnd h, u32 message, uintptr_t w, uintptr_t l) {
    if (message == 0x81) SetWindowLongPtrW(h, -21, *(uintptr_t *)l);
    Dialog *d = (Dialog *)GetWindowLongPtrW(h, -21);
    if (!d) return DefWindowProcW(h, message, w, l);
    switch (message) {
    case 0x111: { // WM_COMMAND
        int id = (int)(w & 0xffff);
        if (w >> 16) break;
        if (id == ID_CHECK) tick(d, SendMessageW(l, 0xf0, 0, 0) == 1);
        else if (id >= ID_RADIO && id < ID_RADIO + (int)d->c->radio_count) choose(d, d->c->radios[id - ID_RADIO].id);
        else if (id != 2 || has_button(d, 2) || (d->c->flags & CANCELLABLE)) press(d, id);
        return 0;
    }
    case 0x10: // WM_CLOSE
        if (has_button(d, 2) || (d->c->flags & CANCELLABLE)) press(d, 2);
        return 0;
    case 0x113: // WM_TIMER
        if (notify_dialog(d, TICK, GetTickCount() - d->started, 0) == 1) d->started = GetTickCount();
        return 0;
    case 0x400 + 102: press(d, (int)w); return 0; // TDM_CLICK_BUTTON
    case END_DIALOG: // by a program: without asking the callback
        if (d->done) return 0;
        end(d, (int)w);
        return 1;
    case 0x400 + 104: return SendMessageW(GetDlgItem(h, ID_PROGRESS), 0x410, w, l);
    case 0x400 + 103: case 0x400 + 107: return SendMessageW(GetDlgItem(h, ID_PROGRESS), 0x40a, w, l); // marquee
    case 0x400 + 105: return SendMessageW(GetDlgItem(h, ID_PROGRESS), 0x401, w, l);
    case 0x400 + 106: return SendMessageW(GetDlgItem(h, ID_PROGRESS), 0x402, w, l);
    case 0x400 + 108: case 0x400 + 114: { // set an element's text: content, expanded, footer, heading
        static const int ids[] = {ID_CONTENT, ID_EXPANDED, ID_FOOTER, ID_HEADING};
        if (w > 3) return 0;
        plain(string(d->c->instance, (const u16 *)l, d->raw), d->shown);
        SetWindowTextW(GetDlgItem(h, ids[w]), d->shown);
        return 1;
    }
    case 0x400 + 110: { // TDM_CLICK_RADIO_BUTTON
        int index = radio_index(d, (int)w);
        if (index < 0) return 0;
        for (int i = 0; i < (int)d->c->radio_count; ++i) SendMessageW(GetDlgItem(h, ID_RADIO + i), 0xf1, i == index, 0);
        choose(d, (int)w);
        return 0;
    }
    case 0x400 + 111: EnableWindow(GetDlgItem(h, (int)w), l != 0); return 0;
    case 0x400 + 112: { // TDM_ENABLE_RADIO_BUTTON
        int index = radio_index(d, (int)w);
        if (index >= 0) EnableWindow(GetDlgItem(h, ID_RADIO + index), l != 0);
        return 0;
    }
    case 0x400 + 113: // TDM_CLICK_VERIFICATION
        if (!has_button(d, ID_CHECK)) return 0;
        SendMessageW(GetDlgItem(h, ID_CHECK), 0xf1, w != 0, 0);
        tick(d, w != 0);
        if (l) SetFocus(GetDlgItem(h, ID_CHECK));
        return 0;
    case 0x02: d->done = 1; break; // WM_DESTROY
    }
    return DefWindowProcW(h, message, w, l);
}
// Windows builds task dialogs as dialogs, so programs close them with
// EndDialog, also from another thread. Returns 0 for any other window.
int wxe_end_task_dialog(uintptr_t h, int result) {
    static const u16 own[] = L"WxeTaskDialog";
    u16 name[16];
    u32 process = 0;
    if (GetClassNameW(h, name, 16) != 13 || __builtin_memcmp(name, own, sizeof own)) return 0;
    if (!GetWindowThreadProcessId(h, &process) || process != GetCurrentProcessId()) return 0;
    return (int)SendMessageW(h, END_DIALOG, (uintptr_t)result, 0);
}
static int register_class(void) {
    static int ready;
    if (__atomic_load_n(&ready, __ATOMIC_ACQUIRE)) return 1;
    struct {
        u32 size, style;
        uintptr_t (__stdcall *proc)(Hwnd, u32, uintptr_t, uintptr_t);
        int extra[2];
        uintptr_t instance, icon, cursor, background;
        const u16 *menu, *name;
        uintptr_t small;
    } c = {sizeof c, 0, dialog_proc, {0}, 0, 0, LoadCursorW(0, 32512), 16, NULL, L"WxeTaskDialog", 0};
    if (!RegisterClassExW(&c)) return __atomic_load_n(&ready, __ATOMIC_ACQUIRE);
    __atomic_store_n(&ready, 1, __ATOMIC_RELEASE);
    return 1;
}

// Layout. The first pass only measures.
typedef struct { Dialog *d; uintptr_t dc, fonts[2]; int width, y, build; } Pass;
static int measure(Pass *p, const u16 *s, int font, int width) {
    int r[4] = {0, 0, width, 0};
    uintptr_t old = SelectObject(p->dc, p->fonts[font]);
    DrawTextW(p->dc, s, -1, r, 0x2410); // DT_CALCRECT | DT_WORDBREAK | DT_EDITCONTROL
    SelectObject(p->dc, old);
    return r[3];
}
static int button_width(Pass *p, const u16 *s) {
    int r[4] = {0};
    uintptr_t old = SelectObject(p->dc, p->fonts[0]);
    DrawTextW(p->dc, s, -1, r, 0x420);
    SelectObject(p->dc, old);
    return r[2];
}
static Hwnd child(Pass *p, const u16 *class, const u16 *text, u32 style, int id, int x, int y, int w, int h, int font) {
    if (!p->build) return 0;
    Hwnd c = CreateWindowExW(0, class, text, 0x50000000 | style, x, y, w, h, p->d->window, (uintptr_t)id, 0, NULL);
    if (c) SendMessageW(c, 0x30, p->fonts[font], 1);
    return c;
}
static void label(Pass *p, const u16 *source, int id, int x, int font, int gap) {
    u16 *shown = p->d->shown;
    plain(string(p->d->c->instance, source, p->d->raw), shown);
    if (!*shown) return;
    int w = p->width - x - 14, h = measure(p, shown, font, w) + 2;
    child(p, L"STATIC", shown, 0x80, id, x, p->y, w, h, font); // SS_NOPREFIX
    p->y += h + gap;
}
static const struct { u32 bit; int id; const u16 *text; } common[] = {
    {1, 1, L"OK"}, {2, 6, L"&Yes"}, {4, 7, L"&No"}, {0x10, 4, L"&Retry"}, {8, 2, L"Cancel"}, {0x20, 8, L"&Close"}};
static void arrange(Pass *p) {
    const Config *c = p->d->c;
    u16 *buffer = p->d->raw;
    int x = 14, links = (c->flags & (COMMAND_LINKS | LINKS_NO_ICON)) && c->button_count;
    p->y = 14;
    uintptr_t icon = 0;
    if (c->flags & HANDLE_ICON) icon = (uintptr_t)c->icon;
    else if (c->icon) {
        static const u16 standard[] = {32515, 32513, 32516, 32518}; // warning, error, information, shield
        u16 number = (u16)(uintptr_t)c->icon;
        icon = number >= 0xfffc ? LoadIconW(0, standard[0xffff - number]) : LoadIconW(c->instance, (uintptr_t)c->icon);
    }
    if (icon) {
        Hwnd i = child(p, L"STATIC", NULL, 3, ID_ICON, x, p->y, 32, 32, 0); // SS_ICON
        if (i) SendMessageW(i, 0x170, icon, 0); // STM_SETICON
        x += 32 + 12;
    }
    int top = p->y;
    label(p, c->heading, ID_HEADING, x, 1, 8);
    label(p, c->content, ID_CONTENT, x, 0, 10);
    label(p, c->expanded, ID_EXPANDED, x, 0, 10);
    if (icon && p->y < top + 40) p->y = top + 40;
    if (c->flags & (PROGRESS | MARQUEE)) {
        child(p, L"msctls_progress32", NULL, c->flags & MARQUEE ? 8 : 0, ID_PROGRESS, x, p->y, p->width - x - 14, 15, 0);
        p->y += 25;
    }
    for (u32 i = 0; i < c->radio_count; ++i) {
        const u16 *s = string(c->instance, c->radios[i].text, buffer);
        int on = !(c->flags & NO_DEFAULT_RADIO) && (c->default_radio ? c->default_radio == c->radios[i].id : !i);
        Hwnd r = child(p, L"BUTTON", s, 9 | (i ? 0 : 0x30000), ID_RADIO + (int)i, x, p->y, p->width - x - 14, 20, 0);
        if (r && on) {
            SendMessageW(r, 0xf1, 1, 0);
            p->d->radio = c->radios[i].id;
        }
        p->y += 22;
    }
    int fallback = c->default_button;
    if (!fallback && c->button_count) fallback = c->buttons[0].id;
    for (u32 i = 0; links && i < c->button_count; ++i) {
        const u16 *s = string(c->instance, c->buttons[i].text, buffer);
        int w = p->width - x - 14, h = measure(p, s, 0, w - 30) + 18;
        child(p, L"BUTTON", s, 0x12100 | (c->buttons[i].id == fallback), c->buttons[i].id, x, p->y, w, h, 0); // BS_LEFT | BS_MULTILINE
        p->y += h + 6;
    }
    p->y += 6;
    // The row of buttons, right aligned.
    int row = 0;
    for (int build = 0, at = 0; build < 2; ++build) {
        if (build) at = p->width - 14 - row + 8;
        for (u32 i = 0; !links && i < c->button_count; ++i) {
            const u16 *s = string(c->instance, c->buttons[i].text, buffer);
            int w = button_width(p, s) + 28;
            if (w < 80) w = 80;
            if (build) child(p, L"BUTTON", s, 0x10000 | (c->buttons[i].id == fallback), c->buttons[i].id, at, p->y, w, 26, 0);
            at += w + 8;
            if (!build) row += w + 8;
        }
        u32 wanted = c->common || c->button_count ? c->common : 1;
        for (u32 i = 0; i < sizeof common / sizeof *common; ++i) {
            if (!(wanted & common[i].bit)) continue;
            if (!fallback) fallback = common[i].id;
            if (build) child(p, L"BUTTON", common[i].text, 0x10000 | (common[i].id == fallback), common[i].id, at, p->y, 80, 26, 0);
            at += 88;
            if (!build) row += 88;
        }
    }
    const u16 *check = string(c->instance, c->check, buffer);
    if (*check) {
        int w = button_width(p, check) + 28;
        int beside = w + w / 4 + row + 28 <= p->width; // the desktop font may be wider than measured
        if (row && !beside) p->y += 34;
        Hwnd h = child(p, L"BUTTON", check, 0x10003, ID_CHECK, 14, p->y + 3, p->width - 28 - (beside ? row : 0), 20, 0);
        if (h && (c->flags & CHECKED)) SendMessageW(h, 0xf1, 1, 0);
        p->d->checked = (c->flags & CHECKED) != 0;
        if (!row || !beside) p->y += 30;
        else p->y += 38;
    } else if (row) p->y += 38;
    label(p, c->footer, ID_FOOTER, 14, 0, 10);
    if (p->build && fallback) SetFocus(GetDlgItem(p->d->window, fallback));
}

u32 WIN(TaskDialogIndirect, 16) TaskDialogIndirect(const Config *c, int *pressed, int *radio, int *checked) {
    if (pressed) *pressed = 0;
    if (radio) *radio = 0;
    if (checked) *checked = 0;
    if (!c || c->size != sizeof *c || c->button_count > 64 || c->radio_count > 64 || (c->button_count && !c->buttons) ||
        (c->radio_count && !c->radios)) return 0x80070057u;
    if (!register_class()) return 0x80004005u;
    Dialog *d = calloc(1, sizeof *d);
    if (!d) return 0x8007000eu;
    d->c = c;
    Pass p = {.d = d, .dc = GetDC(0), .width = c->width ? (int)c->width * 2 : 420};
    p.fonts[0] = CreateFontW(-12, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, L"Segoe UI");
    p.fonts[1] = CreateFontW(-16, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, L"Segoe UI");
    if (p.width < 280) p.width = 280;
    if (p.width > GetSystemMetrics(0) - 40) p.width = GetSystemMetrics(0) - 40;
    arrange(&p);
    u32 style = 0x80c80000u | (c->flags & CAN_MINIMIZE ? 0x20000 : 0); // popup, caption, system menu
    Rect r = {0, 0, p.width, p.y}, over = {0, 0, GetSystemMetrics(0), GetSystemMetrics(1)};
    AdjustWindowRectEx(&r, style, 0, 0);
    int w = r.right - r.left, h = r.bottom - r.top;
    if (c->parent) GetWindowRect(c->parent, &over);
    int x = (over.left + over.right - w) / 2, y = (over.top + over.bottom - h) / 2;
    d->window = CreateWindowExW(0, L"WxeTaskDialog", string(c->instance, c->title, d->raw), style, x < 0 ? 0 : x,
                               y < 0 ? 0 : y, w, h, c->parent, 0, 0, d);
    u32 hr = d->window ? 0 : 0x80004005u;
    if (d->window) {
        p.build = 1;
        arrange(&p);
        notify_dialog(d, CONSTRUCTED, 0, 0);
        int disabled = c->parent && !EnableWindow(c->parent, 0);
        ShowWindow(d->window, 5);
        SetForegroundWindow(d->window);
        d->started = GetTickCount();
        notify_dialog(d, CREATED, 0, 0);
        if (c->flags & TIMER) SetTimer(d->window, 1, 200, NULL);
        uintptr_t message[7]; // MSG takes seven words on PE32 and six on PE32+.
        while (!d->done) {
            int got = GetMessageW(message, 0, 0, 0);
            if (got <= 0) {
                if (!got) PostQuitMessage((int)message[2]); // the outer loop ends as well
                else hr = 0x80004005u;
                break;
            }
            if (!IsDialogMessageW(d->window, message)) {
                TranslateMessage(message);
                DispatchMessageW(message);
            }
        }
        if (disabled) EnableWindow(c->parent, 1);
        if (IsWindow(d->window)) {
            if (c->flags & TIMER) KillTimer(d->window, 1);
            notify_dialog(d, DESTROYED, 0, 0);
            SetWindowLongPtrW(d->window, -21, 0);
            DestroyWindow(d->window);
        }
        if (c->parent) SetForegroundWindow(c->parent);
    }
    ReleaseDC(0, p.dc);
    DeleteObject(p.fonts[0]);
    DeleteObject(p.fonts[1]);
    if (pressed) *pressed = d->pressed;
    if (radio) *radio = d->radio;
    if (checked) *checked = d->checked;
    free(d);
    return hr;
}
u32 WIN(TaskDialog, 32) TaskDialog(Hwnd parent, uintptr_t instance, const u16 *title, const u16 *heading,
                                     const u16 *content, u32 buttons, const u16 *icon, int *pressed) {
    Config c = {.size = sizeof c, .parent = parent, .instance = instance, .common = buttons, .title = title, .icon = icon,
                .heading = heading, .content = content};
    return TaskDialogIndirect(&c, pressed, NULL, NULL);
}

#ifdef _M_IX86
#include "ole_busy32.h"
#endif
