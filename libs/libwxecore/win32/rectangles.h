// SPDX-License-Identifier: MIT
// USER32 RECT operations are local to the PE process. Preserve signed
// endpoints, half-open containment and in-place source/destination use.
typedef struct { int left, top, right, bottom; } UserRect;
typedef struct { int x, y; } UserPoint;

int WIN(SetRect, 20) SetRect(UserRect *r, int l, int t, int right, int bottom) {
    if (!r) return 0;
    *r = (UserRect){l, t, right, bottom};
    return 1;
}
int WIN(SetRectEmpty, 4) SetRectEmpty(UserRect *r) {
    return SetRect(r, 0, 0, 0, 0);
}
int WIN(CopyRect, 8) CopyRect(UserRect *dst, const UserRect *src) {
    if (!dst || !src) return 0;
    *dst = *src;
    return 1;
}
int WIN(IsRectEmpty, 4) IsRectEmpty(const UserRect *r) {
    return !r || r->left >= r->right || r->top >= r->bottom;
}
int WIN(EqualRect, 8) EqualRect(const UserRect *a, const UserRect *b) {
    return a && b && a->left == b->left && a->right == b->right &&
           a->top == b->top && a->bottom == b->bottom;
}
int WIN(PtInRect, 12) PtInRect(const UserRect *r, UserPoint p) {
    return r && r->left <= p.x && p.x < r->right && r->top <= p.y && p.y < r->bottom;
}
int WIN(InflateRect, 12) InflateRect(UserRect *r, u32 x, u32 y) {
    if (!r) return 0;
    r->left -= x;
    r->top -= y;
    r->right += x;
    r->bottom += y;
    return 1;
}
int WIN(OffsetRect, 12) OffsetRect(UserRect *r, u32 x, u32 y) {
    if (!r) return 0;
    r->left += x;
    r->top += y;
    r->right += x;
    r->bottom += y;
    return 1;
}
int WIN(IntersectRect, 12) IntersectRect(UserRect *dst, const UserRect *a, const UserRect *b) {
    if (!dst || !a || !b) return 0;
    SetRect(dst, a->left > b->left ? a->left : b->left, a->top > b->top ? a->top : b->top,
            a->right < b->right ? a->right : b->right, a->bottom < b->bottom ? a->bottom : b->bottom);
    if (!IsRectEmpty(dst)) return 1;
    SetRectEmpty(dst);
    return 0;
}
int WIN(UnionRect, 12) UnionRect(UserRect *dst, const UserRect *a, const UserRect *b) {
    if (!dst || !a || !b) return 0;
    if (IsRectEmpty(a)) {
        if (!IsRectEmpty(b)) return CopyRect(dst, b);
        SetRectEmpty(dst);
        return 0;
    }
    if (IsRectEmpty(b)) return CopyRect(dst, a);
    return SetRect(dst, a->left < b->left ? a->left : b->left, a->top < b->top ? a->top : b->top,
                   a->right > b->right ? a->right : b->right, a->bottom > b->bottom ? a->bottom : b->bottom);
}

// Cut `b` out of `a` where a rectangle remains.
int WIN(SubtractRect, 12) SubtractRect(UserRect *out, const UserRect *a, const UserRect *b) {
    if (!out || !a || !b) return 0;
    UserRect r = *a;
    int l = b->left > a->left ? b->left : a->left, t = b->top > a->top ? b->top : a->top;
    int e = b->right < a->right ? b->right : a->right, d = b->bottom < a->bottom ? b->bottom : a->bottom;
    if (l < e && t < d) {
        if (t == a->top && d == a->bottom) {
            if (l == a->left) r.left = e;
            else if (e == a->right) r.right = l;
        } else if (l == a->left && e == a->right) {
            if (t == a->top) r.top = d;
            else if (d == a->bottom) r.bottom = t;
        }
    }
    if (IsRectEmpty(&r)) r = (UserRect){0};
    *out = r;
    return !IsRectEmpty(&r);
}
