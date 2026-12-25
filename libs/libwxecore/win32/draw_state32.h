// SPDX-License-Identifier: MIT
// Queries of the drawing state of a DC for PE32.
u32 WIN(GetTextColor, 4) GetTextColor(u32 dc) {
    Context *d = context(dc);
    return d ? d->text : UINT32_MAX;
}
u32 WIN(GetBkColor, 4) GetBkColor(u32 dc) {
    Context *d = context(dc);
    return d ? d->background : UINT32_MAX;
}
int WIN(GetBkMode, 4) GetBkMode(u32 dc) {
    Context *d = context(dc);
    return d ? d->opaque : 0;
}
int WIN(GetWindowExtEx, 8) GetWindowExtEx(u32 dc, Point *out) { return out && extent(dc, out); }
int WIN(GetViewportExtEx, 8) GetViewportExtEx(u32 dc, Point *out) { return out && extent(dc, out); }
