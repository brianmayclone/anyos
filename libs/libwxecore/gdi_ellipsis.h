// SPDX-License-Identifier: MIT
// DrawText shortens one line that is too wide: DT_END_ELLIPSIS and
// DT_WORD_ELLIPSIS cut its end, DT_PATH_ELLIPSIS the folders of a path.
enum {
    DT_ELLIPSIS_PATH = 0x4000, DT_ELLIPSIS_END = 0x8000, DT_MODIFY = 0x10000, DT_ELLIPSIS_WORD = 0x40000,
    DT_ELLIPSIS = DT_ELLIPSIS_PATH | DT_ELLIPSIS_END | DT_ELLIPSIS_WORD,
    ELLIPSIS_LIMIT = 4096,
};
// The width as it is drawn, so an ampersand counts only if it shows.
static int ellipsis_width(uintptr_t dc, const uint16_t *s, int n, uint32_t flags) {
    Rect r = {0, 0, 0, 0};
    return n && DrawTextW(dc, s, n, &r, (flags & 0x800) | 0x420) ? r.right : 0;
}
// HEAD units of the text, three dots and what follows from TAIL on.
static int ellipsis_join(uint16_t *out, const uint16_t *s, int head, int tail, int n, uint32_t flags) {
    if (head && head < n && (s[head] & 0xfc00) == 0xdc00) --head; // not half a character
    int marks = 0;
    while (marks < head && s[head - 1 - marks] == '&') ++marks;
    if (!(flags & 0x800) && marks & 1) --head; // would underline a dot
    int k = 0;
    for (int i = 0; i < head; ++i) out[k++] = s[i];
    for (int i = 0; i < 3; ++i) out[k++] = '.';
    for (int i = tail; i < n; ++i) out[k++] = s[i];
    return k;
}
// The longest beginning, at least LEAST units, that fits with the rest.
static int ellipsis_fit(uintptr_t dc, uint16_t *out, const uint16_t *s, int least, int most, int tail, int n,
                        int width, uint32_t flags) {
    while (least < most) {
        const int half = (least + most + 1) / 2;
        if (ellipsis_width(dc, out, ellipsis_join(out, s, half, tail, n, flags), flags) <= width) least = half;
        else most = half - 1;
    }
    return ellipsis_join(out, s, least, tail, n, flags);
}
// The length of the shortened text in OUT, which has room for N + 4 units, or
// 0 if the text stays as it is.
static int ellipsis_text(uintptr_t dc, uint16_t *out, const uint16_t *s, int n, int width, uint32_t flags) {
    if (ellipsis_width(dc, s, n, flags) <= width) return 0;
    if (flags & DT_ELLIPSIS_PATH) {
        int tail = n;
        while (tail && s[tail - 1] != '\\') --tail;
        if (tail > 1) {
            const int k = ellipsis_fit(dc, out, s, 0, tail - 1, tail - 1, n, width, flags);
            if (!(flags & ~(uint32_t)DT_ELLIPSIS_PATH & DT_ELLIPSIS) || ellipsis_width(dc, out, k, flags) <= width) return k;
        }
    }
    return flags & (DT_ELLIPSIS_END | DT_ELLIPSIS_WORD) && n > 1 ? ellipsis_fit(dc, out, s, 1, n - 1, n, n, width, flags) : 0;
}
// Draws a shortened text and stores the result. 0 means that the text fits or
// has several lines, so the caller draws it as usual.
static int ellipsis_draw(uintptr_t dc, const uint16_t *s, int n, Rect *r, uint32_t flags, int *result) {
    if (!s || !r || n < -1 || (flags & 0x30) == 0x10) return 0;
    if (n == -1) for (n = 0; n <= ELLIPSIS_LIMIT && s[n]; ++n) {}
    if (!n || n > ELLIPSIS_LIMIT - 4) return 0;
    // An empty rectangle asks for the size of the whole text.
    if (flags & 0x400 && r->right <= r->left) return 0;
    if (!(flags & 0x20)) for (int i = 0; i < n; ++i) if (s[i] == '\n' || s[i] == '\r') return 0;
    uint16_t local[128], *out = n + 5 <= 128 ? local : malloc((size_t)(n + 5) * sizeof *out);
    if (!out) return 0;
    const int k = ellipsis_text(dc, out, s, n, far_edge(r->right) - r->left, flags);
    if (k) {
        *result = DrawTextW(dc, out, k, r, flags & ~(uint32_t)(DT_ELLIPSIS | DT_MODIFY));
        // The caller leaves room for four more units.
        if (flags & DT_MODIFY) {
            uint16_t *back = (uint16_t *)s;
            for (int i = 0; i < k; ++i) back[i] = out[i];
            back[k] = 0;
        }
    }
    if (out != local) free(out);
    return k != 0;
}
