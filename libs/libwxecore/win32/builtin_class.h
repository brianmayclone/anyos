// SPDX-License-Identifier: MIT
// Classes of the native controls, and classes a program derives from them.
// All controls share one window procedure. Give each of them an address of
// its own, so a registered copy of the class still says what it is.
#pragma once
uintptr_t __stdcall LoadCursorW(uintptr_t, const u16 *);
extern int __stdcall wxe_control_w(u32, u32, u32, u32);
extern int __stdcall wxe_control_a(u32, u32, u32, u32);
// A program's own procedure usually passes creation on to the control's.
// Remember that, so its windows become real controls with a hook in front.
static int base_message(int base, int wide, u32 h, u32 msg, u32 w, u32 l) {
    if (msg == 0x81) {
        u32 index = WxeWindowClassAtom(h, 1) - FIRST_ATOM;
        if (index < COUNT) {
            lock();
            classes[index].control = base + 1;
            unlock();
        }
        return 1;
    }
    if (msg == 1) return 0; // The native control already exists.
    return (wide ? wxe_control_w : wxe_control_a)(h, msg, w, l);
}
#define BASE_CLASS(n)                                                                                   \
    static int __stdcall base_w##n(u32 h, u32 msg, u32 w, u32 l) { return base_message(n, 1, h, msg, w, l); } \
    static int __stdcall base_a##n(u32 h, u32 msg, u32 w, u32 l) { return base_message(n, 0, h, msg, w, l); }
BASE_CLASS(0) BASE_CLASS(1) BASE_CLASS(2)
BASE_CLASS(5) BASE_CLASS(6) BASE_CLASS(7) BASE_CLASS(8)
#undef BASE_CLASS
// Double clicks, redraw on resize as documented for every control.
static const struct {
    const u16 *name;
    const char *ansi;
    int(__stdcall *proc)(u32, u32, u32, u32);
    int(__stdcall *proc_a)(u32, u32, u32, u32);
    u32 style;
} builtin_classes[] = {
    {L"Button", "Button", base_w0, base_a0, 0x408b},       {L"Edit", "Edit", base_w1, base_a1, 0x4088},
    {L"Static", "Static", base_w2, base_a2, 0x4088},       {L"", "", NULL, NULL, 0}, // LISTBOX is a class of its own, list_box.h
    {L"", "", NULL, NULL, 0}, /* SCROLLBAR as well, scroll_control.c */ {L"ComboBox", "ComboBox", base_w5, base_a5, 0x408b},
    {L"RichEdit20A", "RichEdit20A", base_w6, base_a6, 0x4008},
    {L"RichEdit20W", "RichEdit20W", base_w7, base_a7, 0x4008},
    {L"RICHEDIT50W", "RICHEDIT50W", base_w8, base_a8, 0x4008},
};
enum { BUILTIN_CLASSES = sizeof builtin_classes / sizeof *builtin_classes };

// Which control a window procedure belongs to, or -1.
int wxe_base_class(u32 proc) {
    for (int i = 0; i < BUILTIN_CLASSES; ++i)
        if (proc && (proc == U(builtin_classes[i].proc) || proc == U(builtin_classes[i].proc_a))) return i;
    return -1;
}
enum { LISTBOX_ATOM = 0x83, SCROLLBAR_ATOM = 0x84 };
// The number of a control's own class, given by atom or name, or -1.
static int builtin_index(u32 cls, int wide) {
    if (cls <= 65535) return cls >= 0x80 && cls <= 0x85 && cls != LISTBOX_ATOM && cls != SCROLLBAR_ATOM ? (int)cls - 0x80 : -1;
    for (int i = 0; i < BUILTIN_CLASSES; ++i) {
        for (unsigned j = 0; builtin_classes[i].proc; ++j) {
            unsigned c = wide ? ((const u16 *)cls)[j] : ((const u8 *)cls)[j];
            unsigned expected = builtin_classes[i].name[j];
            if (c >= 'A' && c <= 'Z') c += 32;
            if (expected >= 'A' && expected <= 'Z') expected += 32;
            if (c != expected) break;
            if (!c) return i;
        }
    }
    return -1;
}
// Do not retain pointers into the application or its temporary template.
static const u16 *builtin_name(u32 cls, int wide) {
    int i = builtin_index(cls, wide);
    return i < 0 ? NULL : builtin_classes[i].name;
}
