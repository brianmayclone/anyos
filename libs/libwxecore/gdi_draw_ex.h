// SPDX-License-Identifier: MIT
// DRAWTEXTPARAMS contains only 32-bit fields on both Windows ABIs.
typedef struct {
    uint32_t size;
    int tab_length, left, right;
    uint32_t drawn;
} TextParams;

DRAW_EX DrawTextExW(uintptr_t dc, uint16_t *s, int n, Rect *r, uint32_t flags, TextParams *p) {
    if (!p)
        return DrawTextW(dc, s, n, r, flags);
    if (!s || !r || p->size != sizeof(*p) || n < -1 || n > 4096 ||
        !limited(r->left) || !limited(far_edge(r->right)) || !limited(p->left) || !limited(p->right)) {
        SetLastError(87);
        return 0;
    }
    p->drawn = 0;
    if (n == -1) {
        for (n = 0; n <= 4096 && s[n]; ++n) {}
        if (n > 4096) {
            SetLastError(87);
            return 0;
        }
    }
    Rect box = *r;
    box.left += p->left;
    box.right = far_edge(box.right) - p->right;
    int result = DrawTextW(dc, s, n, &box, flags);
    if (result) {
        p->drawn = n;
        if (flags & 0x400) {
            r->right = box.right + p->right;
            r->bottom = box.bottom;
        }
    }
    return result;
}
#undef DRAW_EX
