// SPDX-License-Identifier: MIT
// Numbers, radio buttons and groups in dialogs, for both Windows ABIs.
DISPATCH_IMPORT uintptr_t __stdcall GetWindow(uintptr_t, u32);
int WIN(SetDlgItemInt, 16) SetDlgItemInt(uintptr_t h, int id, u32 value, int is_signed) {
    u16 text[12], *p = text + 11;
    int negative = is_signed && (int)value < 0;
    if (negative) value = 0u - value;
    *p = 0;
    do *--p = (u16)('0' + value % 10); while (value /= 10);
    if (negative) *--p = '-';
    return SetDlgItemTextW(h, id, p);
}
u32 WIN(GetDlgItemInt, 16) GetDlgItemInt(uintptr_t h, int id, int *translated, int is_signed) {
    u16 text[32];
    uint64_t value = 0;
    int n = (int)GetDlgItemTextW(h, id, text, 32), i = 0, ok = 0;
    if (translated) *translated = 0;
    while (i < n && (text[i] == ' ' || text[i] == '\t')) ++i;
    int negative = is_signed && i < n && text[i] == '-';
    if (negative) ++i;
    for (; i < n && text[i] >= '0' && text[i] <= '9'; ++i, ok = 1) {
        value = value * 10 + text[i] - '0';
        if (value > (is_signed ? 0x7fffffffu + (u32)negative : UINT32_MAX)) return 0;
    }
    if (!ok || i != n) return 0;
    if (translated) *translated = 1;
    return negative ? 0u - (u32)value : (u32)value;
}
int WIN(CheckRadioButton, 16) CheckRadioButton(uintptr_t dialog, int first, int last, int chosen) {
    if (!IsWindow(dialog)) return fail(1400);
    for (int id = first; id <= last; ++id) if (GetDlgItem(dialog, id)) CheckDlgButton(dialog, id, id == chosen);
    return 1;
}

// A group starts at a control with WS_GROUP and ends before the next one.
// The search wraps inside it and skips hidden and disabled controls.
uintptr_t WIN(GetNextDlgGroupItem, 12) GetNextDlgGroupItem(uintptr_t dialog, uintptr_t current, int back) {
    if (!IsWindow(dialog) || (current && GetParent(current) != dialog)) return fail(1400);
    uintptr_t first = 0, before = 0, next = 0, last = 0;
    int passed = !current;
    for (uintptr_t h = GetWindow(dialog, 5); h; h = GetWindow(h, 2)) { // GW_CHILD, GW_HWNDNEXT
        if (current && GetWindowLongW(h, -16) & 0x20000) {
            if (passed) break;
            first = before = last = 0;
        }
        if (h == current) {
            passed = 1;
            continue;
        }
        if (!IsWindowVisible(h) || !IsWindowEnabled(h)) continue;
        if (!first) first = h;
        if (!passed) before = h;
        else if (!next) next = h;
        last = h;
    }
    uintptr_t found = back ? (before ? before : last) : (next ? next : first);
    return found ? found : current;
}
