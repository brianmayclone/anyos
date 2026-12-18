// SPDX-License-Identifier: MIT
// Exercise the x64 ABI with high bits in the control ID and the padding
// between NMHDR and the immediately following LITEM.
typedef struct {
    unsigned mask, index, state, state_mask;
    Unit name[48], url[2084];
} Link64Item;
typedef struct {
    struct { uintptr_t from, id; unsigned code; } header;
    Link64Item item;
} ProbeLinkNotification;
static Link64Item link64_item;
static uintptr_t link64_child;
static const uintptr_t link64_id = 0x1234567800000022ull;
static unsigned link64_clicks;
static uintptr_t link64_proc(uintptr_t h, unsigned msg, uintptr_t w, uintptr_t l) {
    (void)h;
    if (msg == 0x4e && l) {
        const ProbeLinkNotification *n = (const ProbeLinkNotification *)l;
        if (w == link64_id && n->header.id == link64_id && n->header.from == link64_child &&
            n->header.code == (unsigned)-2 && n->item.index == 0 && n->item.name[0] == 'A' &&
            n->item.url[0] == '#')
            ++link64_clicks;
    }
    return msg == 0x81;
}

static unsigned child_events;
static uintptr_t child_proc64(uintptr_t h, unsigned msg, uintptr_t w, uintptr_t l) {
    if (msg == 0x81 || msg == 1) {
        const uintptr_t *create = (const uintptr_t *)l;
        if (!create || create[0] != (uintptr_t)&child_events || create[2] != link64_id ||
            !create[3] || create[4] != ((uintptr_t)85 << 32 | 36))
            return msg == 1 ? (uintptr_t)-1 : 0;
        child_events = child_events * 10 + (msg == 0x81 ? 1 : 2);
    }
    if (msg == 2 || msg == 0x82)
        child_events = child_events * 10 + (msg == 2 ? 3 : 4);
    if (msg == 0x8123)
        return w ^ l;
    return msg == 0x81;
}

int test_link_window(int click) {
    uintptr_t user = LoadLibraryA("user32.dll");
    uintptr_t (*field)(uintptr_t, int) = GetProcAddress(user, "GetWindowLongPtrW");
    uintptr_t (*send)(uintptr_t, unsigned, uintptr_t, uintptr_t) = GetProcAddress(user, "SendMessageW");
    int (*valid)(uintptr_t) = GetProcAddress(user, "IsWindow");
    static const uintptr_t cls[10] = {80, (uintptr_t)link64_proc, 0, 0, 0, 0, 0, 0, (uintptr_t)L"Link64", 0};
    uint16_t atom = RegisterClassExW(cls);
    uintptr_t h = CreateWindowExW(0, atom, L"Link test", 0x90000000, 0, 0, 360, 140, 0, 0, 0, NULL);
    if (!atom || !h || !send || !field || !valid)
        return 91;
    static const uintptr_t nested[10] = {80, (uintptr_t)child_proc64, 0, 0, 0, 0, 0, 0, (uintptr_t)L"Child64", 0};
    uint16_t nested_atom = RegisterClassExW(nested);
    uintptr_t custom = CreateWindowExW(0, nested_atom, NULL, 0x42000000, 0, 0, 85, 36, h,
                                       link64_id, 0, &child_events);
    if (!nested_atom || !custom || child_events != 12 || !valid(custom) ||
        field(custom, -8) != h || field(custom, -12) != link64_id ||
        send(custom, 0x8123, 5, link64_id) != (5 ^ link64_id) ||
        !DestroyWindow(custom) || valid(custom) || child_events != 1234)
        return 98;
    child_events = 0;
    custom = CreateWindowExW(0, (uintptr_t)L"child64", L"", 0x42000000, 0, 0, 85, 36, h,
                             link64_id, 0, &child_events);
    if (!custom || child_events != 12)
        return 99;
    uintptr_t child = CreateWindowExW(0, (uintptr_t)L"SysLink",
        L"Open <a id=\"A\" href=\"#local\">test link</a> or <A ID='B'>second</A>.",
        0x50010001, 20, 32, 308, 72, h, link64_id, 0, NULL);
    link64_child = child;
    if (!child || !valid(child) || field(child, -8) != h || field(child, -12) != link64_id ||
        GetWindowThreadProcessId(child, NULL) != GetCurrentThreadId())
        return 92;
    unsigned size[2];
    size[0] = size[1] = 0;
    uintptr_t height = send(child, 0x701, 308, (uintptr_t)size);
    if (!height || !size[0] || size[0] > 308 || size[1] != height ||
        send(child, 0x701, 60, 0) <= height)
        return 93;
    Link64Item *item = &link64_item;
    item->mask = 15;
    item->state_mask = 7;
    if (!send(child, 0x703, 0, (uintptr_t)item) || item->name[0] != 'A' ||
        item->url[0] != '#' || item->state != 2)
        return 94;
    if (click) {
        ShowWindow(h, 5);
        unsigned written;
        WriteFile(GetStdHandle(-11), "WXE_LINK_READY\n", 15, &written, NULL);
        for (unsigned i = 0; i < 8000 && !link64_clicks; ++i) {
            ProbeMessage event;
            if (PeekMessageW(&event, 0, 0, 0, 1))
                DispatchMessageW(&event);
            else
                Sleep(10);
        }
        if (link64_clicks != 1)
            return 95;
    }
    if (!DestroyWindow(child) || valid(child) || field(child, -12))
        return 96;
    child = CreateWindowExW(0, (uintptr_t)L"BUTTON", L"OK", 0x50010000,
                            12, 12, 60, 25, h, 99, 0, NULL);
    if (!child || field(child, -12) != 99 || !DestroyWindow(h) || valid(child))
        return 97;
    if (valid(custom) || child_events != 1234)
        return 99;
    return 90;
}
