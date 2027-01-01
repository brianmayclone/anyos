// SPDX-License-Identifier: MIT
// OLE's server-busy prompt uses the modal controls of TaskDialog. Publish
// the HWND during the callback only and keep the result codes distinct
// from the command IDs used by the dialog template.
#pragma once
typedef struct {
    u32 size, flags, owner;
    const u16 *caption;
    u32 (__stdcall *hook)(u32, u32, u32, u32);
    u32 data, instance, template_name, resource, task;
    u32 *dialog;
} BusyPrompt;
_Static_assert(sizeof(BusyPrompt) == 44, "OLEUIBUSYW");

static u32 __stdcall busy_notify(u32 window, u32 event, u32 value, u32 other, u32 data) {
    (void)other;
    BusyPrompt *p = PTR(data);
    if (event == CREATED) {
        if (p->dialog) *p->dialog = window;
        if (p->hook) p->hook(window, 0x110, 0, data);
    }
    if (event == CLICKED && p->hook && p->hook(window, 0x111, value, GetDlgItem(window, value))) return 1;
    if (event == DESTROYED && p->dialog) *p->dialog = 0;
    return 0;
}

u32 WIN(OleUIBusyW, 4) OleUIBusyW(BusyPrompt *p) {
    if (!p) return 101;
    if (p->size != sizeof *p) return 103;
    if (p->owner && !IsWindow(p->owner)) return 104;
    if (p->template_name || p->resource) return 110;
    if (!p->task) return 116;
    if ((p->flags & 7) == 7) return 112;
    Choice choices[2];
    Config cfg = {.size = sizeof cfg, .parent = p->owner,
                  .title = p->caption ? p->caption : L"Server Busy",
                  .content = p->flags & 8 ? L"The other program is not responding." : L"The other program is busy.",
                  .buttons = choices, .callback = busy_notify, .data = U(p)};
    if (!(p->flags & 2)) choices[cfg.button_count++] = (Choice){604, L"Switch To"};
    if (!(p->flags & 4)) choices[cfg.button_count++] = (Choice){600, L"Retry"};
    if (!(p->flags & 1)) cfg.common = 8;
    int selected = 0;
    if (TaskDialogIndirect(&cfg, &selected, NULL, NULL)) return 112;
    return selected == 604 ? 117 : selected == 600 ? 118 : 2;
}
