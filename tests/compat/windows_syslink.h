#include "windows_raw_input.h"
// The "link" command also exercises a real pointer click on a native link.
typedef struct {
    u32 mask, index, state, state_mask;
    uint16_t name[48], url[2084];
} LinkItem;
static LinkItem link_info;
static u32 link_child, link_clicked;

static int __stdcall link_proc(u32 h, u32 msg, u32 w, u32 l) {
    if (msg == 0x4e && l) {
        const u32 *header = (const u32 *)l;
        const LinkItem *item = (const LinkItem *)(header + 3);
        if (header[0] == link_child && header[1] == 34 && w == 34 && header[2] == (u32)-2 &&
            !item->index && item->name[0] == 'A' && item->url[0] == '#')
            link_clicked = 1;
        return 0;
    }
    return DefWindowProcW(h, msg, w, l);
}

static int syslink_test(int interactive) {
    u32 wc[12] = {48, 0, (u32)link_proc, 0, 0, loaded, 0, 0, 0, 0, (u32)L"LinkProbe", 0};
    u32 atom = RegisterClassExW(wc);
    u32 h = CreateWindowExW(0, atom, L"Link test", 0x90000000, 0, 0, 360, 140, 0, 0, loaded, 0);
    if (!atom || !h)
        return 91;
    u32 child = CreateWindowExW(0, (u32)L"SysLink",
        L"Open <a id=\"A\" href=\"#local\">test link</a> or <A ID='B'>second</A>.",
        0x50010001, 20, 32, 308, 0, h, 34, loaded, 0);
    link_child = child;
    u32 dimensions[2] = {0};
    int height = SendMessageW(child, 0x701, 308, (u32)dimensions);
    if (!child || height <= 0 || !dimensions[0] || dimensions[0] > 308 || dimensions[1] != (u32)height ||
        SendMessageW(child, 0x701, 60, 0) <= height || !MoveWindow(child, 20, 32, 308, height, 1))
        return 92;
    LinkItem *item = &link_info;
    item->mask = 15;
    item->state_mask = 7;
    if (!SendMessageW(child, 0x703, 0, (u32)item) || item->name[0] != 'A' || item->name[1] ||
        item->url[0] != '#' || item->url[5] != 'l' || item->url[6] || item->state != 2)
        return 93;
    item->index = 1;
    if (!SendMessageW(child, 0x703, 0, (u32)item) || item->name[0] != 'B' || item->url[0])
        return 94;
    item->mask = 3;
    item->state = 4;
    if (!SendMessageW(child, 0x702, 0, (u32)item) || !SendMessageW(child, 0x703, 0, (u32)item) ||
        item->state != 4)
        return 95;
    item->index = 2;
    if (SendMessageW(child, 0x703, 0, (u32)item))
        return 96;
    if (!raw_registration_test(h, interactive == 2))
        return 99;
    if (interactive) {
        OutputDebugStringA("WXE_LINK_READY\n");
        for (u32 n = 0; n < 8000 && (interactive == 2 ? raw_buttons != 3 : !link_clicked); ++n) {
            u32 event[7];
            if (PeekMessageW(event, 0, 0, 0, 1)) {
                if (event[1] == 0xff) {
                    if (!raw_message_test(event[0], event[3]))
                        return 100;
                } else
                    DispatchMessageW(event);
            } else
                Sleep(10);
        }
        if (interactive == 2 ? raw_buttons != 3 : !link_clicked)
            return 97;
    }
    if (!DestroyWindow(h) || !UnregisterClassW((const uint16_t *)atom, loaded))
        return 98;
    return 90;
}
