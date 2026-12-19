// Native events contain only a control handle and a link index. Assemble
// the NMLINK on the PE thread for one synchronous WM_NOTIFY callback.
void wxe_link_click(uintptr_t parent, uintptr_t child, u32 index) {
    if (!child || GetParent(child) != parent)
        return;
    typedef struct {
        struct {
            uintptr_t from, id;
            u32 code;
        } header;
        struct {
            u32 mask, index, state, state_mask;
            u16 name[48], url[2084];
        } item;
    } LinkEvent;
    _Static_assert(offsetof(LinkEvent, item) == 3 * sizeof(uintptr_t), "NMHDR ABI");
    LinkEvent *event = malloc(sizeof *event);
    if (!event)
        return;
    event->header.from = child;
#ifdef _M_IX86
    event->header.id = GetWindowLongW(child, -12);
#else
    event->header.id = GetWindowLongPtrW(child, -12);
#endif
    if (index == UINT32_MAX) {
        event->header.code = (u32)-551; // TCN_SELCHANGE
        SendMessageW(parent, 0x4e, event->header.id, (uintptr_t)event);
        free(event);
        return;
    }
    event->header.code = (u32)-2; // NM_CLICK
    event->item.mask = 15;
    event->item.index = index;
    event->item.state_mask = 7;
    if (SendMessageW(child, 0x703, 0, (uintptr_t)&event->item) && (event->item.state & 2))
        SendMessageW(parent, 0x4e, event->header.id, (uintptr_t)event);
    free(event);
}
