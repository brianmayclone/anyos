// SPDX-License-Identifier: MIT
// Modeless dialogs and ordinary window classes share the same MSG pump.
// Keep callbacks in the caller's thread and never hold the queue lock
// across a dialog procedure or a round trip to anyUI.
DISPATCH_IMPORT uintptr_t GetParent(uintptr_t);
DISPATCH_IMPORT short GetKeyState(int);
DISPATCH_IMPORT uintptr_t GetNextDlgTabItem(uintptr_t, uintptr_t, int);
DISPATCH_IMPORT uintptr_t GetFocus(void);
DISPATCH_IMPORT uintptr_t SetFocus(uintptr_t);
DISPATCH_IMPORT uintptr_t GetDlgItem(uintptr_t, int);
DISPATCH_IMPORT int IsWindowEnabled(uintptr_t);
uintptr_t WIN(SendMessageW, 16) SendMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
DISPATCH_IMPORT int TranslateMessage(const WinMessage *);
DISPATCH_IMPORT uintptr_t DispatchMessageW(const WinMessage *);
DISPATCH_IMPORT uintptr_t DispatchMessageA(const WinMessage *);

static int dialog_contains(uintptr_t dialog, uintptr_t h) {
    if (!dialog || !h || WxeWindowOwner(dialog) != me())
        return 0;
    for (unsigned depth = 0; h && depth < WINDOWS; ++depth) {
        if (h == dialog)
            return 1;
        h = GetParent(h);
    }
    return 0;
}

static int process_dialog_key(uintptr_t dialog, const WinMessage *msg) {
    uintptr_t key = msg->w;
    if (msg->msg != 0x100 || (key != 9 && key != 13 && key != 27))
        return 0;
    uintptr_t target = msg->h;
    if (target == dialog) {
        uintptr_t focus = GetFocus();
        if (focus && dialog_contains(dialog, focus))
            target = focus;
    }
    uintptr_t code = SendMessageW(target, 0x87, key, (uintptr_t)msg); // WM_GETDLGCODE
    if ((code & 4) || (key == 9 && (code & 2)))
        return 0; // DLGC_WANTALLKEYS / DLGC_WANTTAB
    if (key == 9) {
        uintptr_t next = GetNextDlgTabItem(dialog, target == dialog ? 0 : target,
                                            GetKeyState(0x10) < 0);
        if (!next)
            return 0;
        SetFocus(next);
        return 1;
    }
    u32 id = 2; // IDCANCEL
    if (key == 13) {
        u32 def = (u32)SendMessageW(dialog, 0x400, 0, 0); // DM_GETDEFID
        id = (def >> 16) == 0x534b ? def & 0xffff : 1;
    }
    uintptr_t button = GetDlgItem(dialog, id);
    if (button && !IsWindowEnabled(button))
        return 1;
    SendMessageW(dialog, 0x111, id, button); // WM_COMMAND, BN_CLICKED
    return 1;
}

static int dialog_message(uintptr_t dialog, const WinMessage *msg, int wide) {
    if (!msg || msg->msg == 0x12 || !dialog_contains(dialog, msg->h))
        return 0;
    if (!process_dialog_key(dialog, msg)) {
        TranslateMessage(msg);
        if (wide)
            DispatchMessageW(msg);
        else
            DispatchMessageA(msg);
    }
    return 1;
}

int WIN(IsDialogMessageW, 8) IsDialogMessageW(uintptr_t dialog, const WinMessage *msg) {
    return dialog_message(dialog, msg, 1);
}
int WIN(IsDialogMessageA, 8) IsDialogMessageA(uintptr_t dialog, const WinMessage *msg) {
    return dialog_message(dialog, msg, 0);
}
