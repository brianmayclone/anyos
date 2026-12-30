// SPDX-License-Identifier: MIT
// What DefWindowProc does with input that a window did not take: the wheel goes
// on to the window around, and the right button or Shift+F10 asks for the menu
// of the place with WM_CONTEXTMENU. For both widths.
#pragma once
u32 wxe_menu_pending(uintptr_t, u32);
void wxe_menu_activate(uintptr_t, uintptr_t, u32);
uintptr_t WIN(GetMenu, 4) GetMenu(uintptr_t);

static void menu_command(uintptr_t h, uintptr_t key) {
    uintptr_t root = GetAncestor(h, 2);
    if (root > 1 && GetMenu(root)) SendMessageW(root, 0x112, 0xf100, key);
}

static int default_input(uintptr_t h, u32 msg, uintptr_t w, uintptr_t l, uintptr_t *result) {
    enum { WM_CONTEXTMENU = 0x7b, WM_KEYUP = 0x101, WM_SYSKEYDOWN = 0x104, WM_RBUTTONUP = 0x205, WM_NCRBUTTONUP = 0xa5,
           WM_MOUSEWHEEL = 0x20a, WM_MOUSEHWHEEL = 0x20e, VK_SHIFT = 0x10, VK_APPS = 0x5d, VK_F10 = 0x79 };
    *result = 0;
    switch (msg) {
    case WM_MOUSEWHEEL:
    case WM_MOUSEHWHEEL:
    case WM_CONTEXTMENU:
        if (GetWindowLongW(h, -16) & 0x40000000) { // WS_CHILD
            const uintptr_t around = GetAncestor(h, 1);
            if (around > 1) *result = SendMessageW(around, msg, w, l);
        }
        return 1;
    case WM_RBUTTONUP: {
        int at[2] = {(int16_t)l, (int16_t)((u32)l >> 16)};
        if (ClientToScreen(h, (void *)at)) SendMessageW(h, WM_CONTEXTMENU, h, (u16)at[0] | (u32)at[1] << 16);
        return 1;
    }
    case WM_NCRBUTTONUP: SendMessageW(h, WM_CONTEXTMENU, h, l); return 1;
    // From the keyboard there is no place, which -1 says.
    case 0x112: // WM_SYSCOMMAND
        if ((w & 0xfff0) != 0xf100) return 0;
        uintptr_t bar = GetMenu(h);
        if (bar) wxe_menu_activate(h, bar, (u16)l);
        return 1;
    case WM_SYSKEYDOWN:
        if (w == VK_F10 && GetKeyState(VK_SHIFT) < 0) {
            wxe_menu_pending(h, 0);
            SendMessageW(h, WM_CONTEXTMENU, h, (uintptr_t)-1);
        } else {
            wxe_menu_pending(h, w == 0x12 || (w == VK_F10 && !(l & (1u << 29)) &&
                             GetKeyState(0x11) >= 0) ? (u32)w : 0);
        }
        return 1;
    case 0x105: // WM_SYSKEYUP. After Alt+another key, Alt ends with WM_KEYUP.
        if (wxe_menu_pending(h, 0) == w && (w == VK_F10 || w == 0x12)) menu_command(h, 0);
        return 1;
    case 0x106: // WM_SYSCHAR
        wxe_menu_pending(h, 0);
        if (w && (l & (1u << 29))) menu_command(h, w);
        return 1;
    case 0x08: // WM_KILLFOCUS
    case 0x1f: // WM_CANCELMODE
        wxe_menu_pending(h, 0);
        return 0;
    case WM_KEYUP:
        if (w == 0x12) wxe_menu_pending(h, 0);
        if (w == VK_APPS) SendMessageW(h, WM_CONTEXTMENU, h, (uintptr_t)-1);
        return 1;
    }
    return 0;
}
